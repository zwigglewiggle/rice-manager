//! Optional application refreshes never decide whether a WM switch commits.
use crate::{
    hypr::session::Stack,
    process::run,
    store::{Profile, Store, read, write},
    transaction::Active,
};
use anyhow::{Context, Result, bail, ensure};
use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{env, fs, path::Path};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum App {
    Waybar,
    Mako,
    Dunst,
    Kitty,
    Swaync,
    Foot,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Backend {
    #[default]
    None,
    Awww,
    Swww,
    Swaybg,
    Hyprpaper,
    Feh,
}

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Effects {
    pub stack: Option<Stack>,
    pub apps: Vec<App>,
    pub wallpaper: Option<String>,
    pub backend: Backend,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inherited_wallpaper: bool,
    pub palette: Vec<String>,
    pub vim: Option<String>,
}

impl Effects {
    // Layer file and colour changes over the current session. A preview image
    // without an active backend must not stop a running wallpaper service.
    pub fn over(&self, base: &Effects) -> Effects {
        let mut merged = base.clone();
        merged.inherited_wallpaper = self.backend == Backend::None && base.backend != Backend::None;
        if self.backend != Backend::None {
            merged.backend = self.backend;
            merged.wallpaper = self.wallpaper.clone();
        }
        if !self.palette.is_empty() {
            merged.palette = self.palette.clone();
        }
        if self.vim.is_some() {
            merged.vim = self.vim.clone();
        }
        for app in &self.apps {
            if !merged.apps.contains(app) {
                merged.apps.push(*app);
            }
        }
        merged
    }

    pub fn assets(&self) -> impl Iterator<Item = &String> {
        self.wallpaper.iter().chain(self.vim.iter())
    }
}

pub fn validate_palette(colors: &[String]) -> Result<()> {
    ensure!(
        colors.is_empty()
            || colors.len() == 6
                && colors.iter().all(|c| c.len() == 7
                    && c.starts_with('#')
                    && c[1..].bytes().all(|b| b.is_ascii_hexdigit())),
        "Use six #RRGGBB colors"
    );
    Ok(())
}

pub fn palette_from(data: &Value) -> Result<Vec<String>> {
    let get = |v: &Value| {
        v.as_str()
            .or_else(|| v["default"]["color"].as_str())
            .or_else(|| v["dark"]["color"].as_str())
            .map(str::to_owned)
    };
    let primary = if data["colors"]["surface"].is_null() {
        data
    } else {
        &data["colors"]
    };
    let mut colors: Vec<_> = [
        "surface",
        "on_surface",
        "primary",
        "secondary",
        "tertiary",
        "error",
    ]
    .iter()
    .filter_map(|k| get(&primary[*k]))
    .collect();
    if colors.is_empty() {
        colors = [0, 7, 4, 5, 6, 1]
            .iter()
            .filter_map(|n| get(&data["colors"][format!("color{n}")]))
            .collect();
    }
    if colors.is_empty()
        && let Some(values) = data.as_array()
    {
        colors = values.iter().filter_map(get).collect();
    }
    validate_palette(&colors)?;
    ensure!(!colors.is_empty(), "Unrecognized palette");
    Ok(colors)
}

impl Store {
    pub fn auto_palette(&self, p: &Profile) -> Result<Vec<String>> {
        for (k, b) in &p.files {
            if k.ends_with("colors.json")
                && let Ok(v) = serde_json::from_slice::<Value>(&self.bytes(&b.hash)?)
                && let Ok(colors) = palette_from(&v)
            {
                return Ok(colors);
            }
        }
        Ok(vec![])
    }
    pub fn palette_file(&self, path: &Path) -> Result<Vec<String>> {
        palette_from(&read(path)?)
    }

    pub fn publish_vim(&self, active: &Active) -> Result<()> {
        let path = self.root.join("vim.json");
        if !path.exists() && active.name.is_none() {
            return Ok(());
        }
        write(
            &path,
            &json!({"name":active.name,"palette":active.effects.palette,"vim":active.effects.vim}),
        )
    }

    pub fn capture_screen(&self) -> Result<Vec<u8>> {
        crate::hypr::session::unlocked()?;
        let tmp = tempfile::tempdir()?;
        let img = tmp.path().join("preview.png");
        let p = img.to_str().context("Invalid path")?;
        if env::var_os("WAYLAND_DISPLAY").is_some() {
            if env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() {
                let monitors: Vec<Value> =
                    serde_json::from_str(&run("hyprctl", &["-j", "monitors"])?)?;
                let monitor = monitors
                    .iter()
                    .find(|m| m["focused"] == true)
                    .context("No focused monitor")?;
                run(
                    "grim",
                    &[
                        "-o",
                        monitor["name"].as_str().context("No monitor name")?,
                        p,
                    ],
                )?;
            } else {
                run("grim", &[p])?;
            }
        } else if env::var_os("DISPLAY").is_some() {
            run(
                if crate::desktop::installed("maim") {
                    "maim"
                } else {
                    "scrot"
                },
                &[p],
            )?;
        } else {
            bail!("No graphical session");
        }
        let data = fs::read(img)?;
        ensure!(data.starts_with(b"\x89PNG\r\n\x1a\n"), "Invalid screenshot");
        Ok(data)
    }

    pub fn set_capture(&self, name: Option<String>, clear: bool) -> Result<()> {
        let current = self.state()?.active.name;
        let name = name.or(current.clone()).context("No active profile")?;
        let mut p = self.load(&name, true)?;
        p.preview = if clear {
            None
        } else {
            ensure!(
                Some(&name) == current.as_ref(),
                "Capture the active profile only"
            );
            Some(self.put(&self.capture_screen()?)?)
        };
        write(&self.manifest(&name)?, &p)
    }

    fn set_wallpaper(&self, old: &Effects, next: &Effects) -> Result<()> {
        if (old.inherited_wallpaper || next.inherited_wallpaper)
            && old.backend == next.backend
            && old.wallpaper == next.wallpaper
        {
            return Ok(());
        }
        let pin = self.root.join("swaybg.json");
        // A transient unit may survive a failed stop or a files-only recovery.
        // Keep its object reachable and retry until systemd confirms it is gone.
        if old.backend == Backend::Swaybg && !pin.try_exists()? {
            write(&pin, &old.wallpaper)?;
        }
        if pin.try_exists()? {
            let unit = "rice-manager-wallpaper.service";
            if let Err(error) = run("systemctl", &["--user", "stop", unit]) {
                let state = run(
                    "systemctl",
                    &["--user", "show", unit, "-p", "LoadState", "--value"],
                );
                if !state.is_ok_and(|s| s == "not-found") {
                    return Err(error);
                }
            }
            fs::remove_file(&pin)?;
        }
        if next.backend == Backend::None {
            return Ok(());
        }
        let hash = next.wallpaper.as_ref().context("Missing wallpaper")?;
        let path = self.root.join("objects").join(hash);
        let path = path.to_str().context("Invalid wallpaper path")?;
        match next.backend {
            Backend::None => {}
            Backend::Awww => {
                run("awww", &["img", path])?;
            }
            Backend::Swww => {
                run("swww", &["img", path])?;
            }
            Backend::Feh => {
                run("feh", &["--no-fehbg", "--bg-fill", path])?;
            }
            Backend::Hyprpaper => {
                // An empty monitor name applies the image to every output.
                run(
                    "hyprctl",
                    &["hyprpaper", "wallpaper", &format!(",{path},cover")],
                )?;
            }
            Backend::Swaybg => {
                // Pin before spawning, including the ambiguous timeout case.
                write(&pin, hash)?;
                run(
                    "systemd-run",
                    &[
                        "--user",
                        "--collect",
                        "--unit=rice-manager-wallpaper",
                        "--service-type=exec",
                        "--setenv=WAYLAND_DISPLAY",
                        "--property=PartOf=graphical-session.target",
                        "--expand-environment=no",
                        "--",
                        "swaybg",
                        "-i",
                        path,
                        "-m",
                        "fill",
                    ],
                )?;
            }
        }
        Ok(())
    }

    pub fn reload_apps(&self, old: &Effects, next: &Effects) {
        if let Err(e) = self.set_wallpaper(old, next) {
            eprintln!("Warning: wallpaper: {e:#}");
        }
        let mut apps = old.apps.clone();
        for app in &next.apps {
            if !apps.contains(app) {
                apps.push(*app);
            }
        }
        for app in apps {
            let result = match app {
                App::Waybar => signal("waybar", "USR2"),
                App::Kitty => signal("kitty", "USR1"),
                App::Mako => run("makoctl", &["reload"]),
                App::Dunst => run("dunstctl", &["reload"]),
                App::Swaync => {
                    run("swaync-client", &["-R"]).and_then(|_| run("swaync-client", &["-rs"]))
                }
                App::Foot => {
                    eprintln!(
                        "Foot: validating configuration. Open a new terminal to apply changes."
                    );
                    run("foot", &["--check-config"])
                }
            };
            if let Err(e) = result {
                eprintln!("Warning: {app:?} refresh failed: {e:#}");
            }
        }
    }
}

fn signal(app: &str, sig: &str) -> Result<String> {
    // SAFETY: geteuid has no preconditions or side effects.
    let uid = unsafe { libc::geteuid() }.to_string();
    let mut args = vec!["--signal", sig, "--euid", &uid, "--exact"];
    let display = env::var("WAYLAND_DISPLAY")
        .map(|v| format!("WAYLAND_DISPLAY={v}"))
        .or_else(|_| env::var("DISPLAY").map(|v| format!("DISPLAY={v}")))
        .context("No display")?;
    args.extend(["--env", &display, app]);
    run("pkill", &args)
}

use super::{
    Collection, Store, copy, home,
    session::{self, Info, LIVE, Stack},
    source,
    switch::{self, LUA},
    write,
};
use anyhow::{Context, Result, ensure};
use clap::Parser;
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Parser)]
pub struct Options {
    name: String,
    #[arg(long)]
    base: Option<String>,
    #[arg(long)]
    vim: Option<PathBuf>,
    #[arg(long)]
    from_dir: Option<PathBuf>,
    #[arg(long)]
    lua: Option<PathBuf>,
    #[arg(long)]
    style: Option<PathBuf>,
    #[arg(long)]
    wallpaper: Option<PathBuf>,
    #[arg(long, default_value = "none")]
    bar: String,
    #[arg(long, default_value = "none")]
    notifications: String,
    #[arg(long, default_value = "awww")]
    background: String,
    #[arg(long, default_value = "rofi")]
    launcher: String,
    #[arg(long, default_value = "bar")]
    window: String,
    #[arg(long)]
    no_polkit: bool,
}

fn style(file: &Path) -> Result<String> {
    let raw = fs::read_to_string(file)?;
    let mut scope = vec![];
    let mut out = String::new();
    for line in raw.lines() {
        let line = line.split('#').next().unwrap().trim();
        if let Some(name) = line.strip_suffix('{') {
            scope.push(name.trim());
            continue;
        }
        if line == "}" {
            scope.pop();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        let [group] = scope.as_slice() else { continue };
        let max = match (*group, key) {
            ("general", "gaps_in") | ("decoration", "rounding") => 100,
            ("general", "gaps_out") => 150,
            ("general", "border_size") => 15,
            ("general", "col.active_border" | "col.inactive_border") => {
                let hex = value.strip_suffix(')').and_then(|v| {
                    v.strip_prefix("rgb(")
                        .filter(|s| s.len() == 6)
                        .or_else(|| v.strip_prefix("rgba(").filter(|s| s.len() == 8))
                });
                if hex.is_some_and(|s| s.bytes().all(|c| c.is_ascii_hexdigit())) {
                    out.push_str(&format!(
                        "hl.config({{general={{col={{{}=\"{value}\"}}}}}})\n",
                        &key[4..]
                    ));
                }
                continue;
            }
            _ => continue,
        };
        if let Ok(n) = value.parse::<u32>()
            && n <= max
        {
            out.push_str(&format!("hl.config({{{group}={{{key}={n}}}}})\n"));
        }
    }
    ensure!(!out.is_empty(), "No supported style values");
    Ok(out)
}

fn clean_tree(dir: &Path) -> Result<()> {
    ensure!(
        !dir.is_symlink() && dir.is_dir(),
        "Expected a plain directory"
    );
    for item in fs::read_dir(dir)? {
        let item = item?;
        let kind = item.file_type()?;
        if kind.is_dir() {
            clean_tree(&item.path())?;
        } else {
            ensure!(kind.is_file(), "Unsupported linked or special file");
        }
    }
    Ok(())
}

fn modular(dir: &Path, base: &Path, o: &Options) -> Result<()> {
    let stack = Stack {
        shell: "modular".into(),
        bar: o.bar.clone(),
        background: o.background.clone(),
        launcher: o.launcher.clone(),
        notifications: o.notifications.clone(),
        polkit: !o.no_polkit,
        window: o.window.clone(),
    };
    stack.validate()?;
    let root = dir.join("home");
    let source = base.join("home");
    let live = root.join(LIVE);
    fs::create_dir_all(&live)?;
    for (rel, _) in switch::managed(&stack) {
        let src = source.join(&rel);
        if rel == LIVE || !src.try_exists()? {
            continue;
        }
        let dst = root.join(&rel);
        fs::create_dir_all(dst.parent().unwrap())?;
        copy(&src, &dst)?;
    }
    let folder = o.from_dir.as_ref().map(|p| {
        if p.join(".config").is_dir() {
            p.join(".config")
        } else {
            p.clone()
        }
    });
    let mut found = false;
    for part in [
        "waybar", "rofi", "wofi", "fuzzel", "mako", "dunst", "eww", "ags",
    ] {
        let src = if let Some(f) = &folder
            && f.join(part).is_dir()
        {
            found = true;
            f.join(part)
        } else {
            source.join(LIVE).join(part)
        };
        if src.is_dir() {
            clean_tree(&src)?;
            copy(&src, &live.join(part))?;
        }
    }
    ensure!(found || folder.is_none(), "No supported component found");
    let was_ii = session::info(base)?.stack.ii();
    if stack.background != "none" {
        let file = match &o.wallpaper {
            Some(p) => p.clone(),
            None if was_ii => session::wallpaper(base)?,
            None => session::wallpaper(&source.join(LIVE))?,
        };
        let ext = file
            .extension()
            .and_then(|s| s.to_str())
            .context("Missing wallpaper extension")?
            .to_lowercase();
        ensure!(
            matches!(
                ext.as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp"
            ),
            "Unsupported wallpaper"
        );
        let name = format!("wallpaper.{ext}");
        fs::copy(file, live.join(&name))?;
        if stack.background == "hyprpaper" {
            fs::write(
                live.join("hyprpaper.conf"),
                format!(
                    "wallpaper {{\n    monitor =\n    path = {}\n    fit_mode = cover\n}}\n",
                    home()?.join(LIVE).join(name).display()
                ),
            )?;
        }
    }
    let lua = root.join(LUA);
    let mut code = if let Some(file) = &o.lua {
        let entry = if file.is_dir() {
            clean_tree(file)?;
            session::cmd(
                "rsync",
                &[
                    "-a",
                    "--exclude=/monitors.conf",
                    "--exclude=/workspaces.conf",
                    "--exclude=/hypridle.conf",
                    "--",
                    &format!("{}/", file.display()),
                    lua.parent().unwrap().to_str().context("Invalid path")?,
                ],
            )?;
            file.join("hyprland.lua")
        } else {
            file.clone()
        };
        ensure!(
            entry.extension().is_some_and(|x| x == "lua"),
            "Expected Lua"
        );
        let mut s = fs::read_to_string(entry)?;
        ensure!(!s.contains("rice start"), "Autostart already present");
        if !s.contains("hypridle") {
            s.push_str("\nhl.on(\"hyprland.start\",function() hl.exec_cmd(\"hypridle\") end)\n");
        }
        s
    } else {
        let original = fs::read_to_string(&lua)?;
        let mut lines = vec![];
        for line in original.split("-- RICE COMPONENTS").next().unwrap().lines() {
            if line.contains("bin/rice launch") || line.contains("bin/rice menu") {
                continue;
            }
            let mut line = line.to_owned();
            if was_ii {
                for s in [
                    " && qs -c ii ipc call cliphistService update",
                    "qs -c ii ipc call TEST_ALIVE || ",
                    "qs -c ii ipc call brightness increment || ",
                    "qs -c ii ipc call brightness decrement || ",
                ] {
                    line = line.replace(s, "");
                }
                if [
                    "quickshell",
                    "qs -",
                    "bin/qs",
                    "__restore_video_wallpaper",
                    "Super + Tab\"",
                    "Super+Shift + F12\"",
                    "illogical-impulse/config.json",
                ]
                .iter()
                .any(|s| line.contains(s))
                {
                    continue;
                }
            }
            lines.push(line);
        }
        lines.join("\n")
    };
    if let Some(path) = &o.style {
        code.push('\n');
        code.push_str(&style(path)?);
    }
    let bindings = r#"hl.bind("Super + Tab",hl.dsp.exec_cmd("~/.local/bin/rice launch"),{})
hl.bind("Super+Shift + F12",hl.dsp.exec_cmd("~/.local/bin/rice menu"),{})"#;
    let anchor = "hl.define_submap(\"global\",function()";
    if code.contains(anchor) {
        code = code.replacen(anchor, &format!("{anchor}\n{bindings}"), 1);
    }
    code.push_str("\n-- RICE COMPONENTS\nhl.on(\"hyprland.start\",function() hl.exec_cmd(\"~/.local/bin/rice start\") end)\n");
    if !code.contains(anchor) {
        code.push_str(bindings);
        code.push('\n');
    }
    fs::write(lua, code)?;
    switch::inherit_vim(dir, base, o.vim.as_deref())?;
    write(
        &dir.join("info.json"),
        &Info {
            name: o.name.clone(),
            stack,
            wallpaper: String::new(),
        },
    )?;
    switch::seal(dir)?;
    switch::validate(dir)?;
    Ok(())
}

impl Collection {
    pub fn create(&self, store: &Store, o: Options, save: bool) -> Result<()> {
        let name = &o.name;
        let base = source()?;
        let dst = base.join("profiles").join(name);
        ensure!(
            !store.manifest(name)?.try_exists()?
                && !dst.try_exists()?
                && !self
                    .profiles
                    .keys()
                    .any(|n| n.to_lowercase() == name.to_lowercase()),
            "Name in use"
        );
        let tmp = tempfile::tempdir_in(&base)?;
        let dir = tmp.path().join("new");
        let current = session::current()?;
        if save {
            let src = self.intact(store, &current)?;
            switch::snapshot(&dir, name, &session::active()?, &src, o.vim.as_deref())?;
        } else {
            let src = self.intact(store, o.base.as_ref().unwrap_or(&current))?;
            modular(&dir, &src, &o)?;
        }
        fs::rename(&dir, &dst)?;
        if let Err(e) = Self::import(store) {
            fs::rename(&dst, &dir)?;
            return Err(e);
        }
        if save {
            write(&base.join("current.json"), name)?;
        }
        Ok(())
    }
}

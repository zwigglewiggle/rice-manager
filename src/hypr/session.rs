use super::{
    helpers::{polkit, qs},
    home,
};
use crate::desktop::{executable, unlocked};
pub use crate::process::run as cmd;
use crate::store::{digest, read};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread::sleep,
    time::Duration,
};

pub const LIVE: &str = ".local/share/rice/active";
pub const SHELL: &str = ".config/quickshell/ii/shell.qml";

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct Stack {
    pub shell: String,
    pub launcher: String,
    pub background: String,
    pub bar: String,
    pub notifications: String,
    pub window: String,
    pub polkit: bool,
}
impl Default for Stack {
    fn default() -> Self {
        Self {
            shell: "ii".into(),
            launcher: "rofi".into(),
            background: "none".into(),
            bar: "none".into(),
            notifications: "none".into(),
            window: "bar".into(),
            polkit: true,
        }
    }
}

#[derive(Deserialize, Serialize)]
pub struct Info {
    pub name: String,
    #[serde(default)]
    pub stack: Stack,
    #[serde(default)]
    pub wallpaper: String,
}

pub fn info(dir: &Path) -> Result<Info> {
    let i: Info = read(&dir.join("info.json"))?;
    i.stack.validate()?;
    Ok(i)
}

pub fn wallpaper(root: &Path) -> Result<PathBuf> {
    let mut files = vec![];
    for entry in fs::read_dir(root)? {
        let path = entry?.path();
        if path.file_stem().is_some_and(|s| s == "wallpaper") && path.is_file() {
            files.push(path);
        }
    }
    ensure!(
        files.len() == 1,
        "Expected one wallpaper under {}",
        root.display()
    );
    Ok(files.remove(0))
}

fn unit(role: &str) -> Result<String> {
    let sig = env::var("HYPRLAND_INSTANCE_SIGNATURE")?;
    ensure!(!sig.is_empty(), "No Hyprland session");
    Ok(format!(
        "rice-{}-{role}.service",
        &digest(sig.as_bytes())[..12]
    ))
}
fn running(unit: &str) -> bool {
    cmd("systemctl", &["--user", "is-active", "--quiet", unit]).is_ok()
}
fn wait(mut ready: impl FnMut() -> bool, message: &str) -> Result<()> {
    let start = std::time::Instant::now();
    while start.elapsed() < Duration::from_secs(8) {
        if ready() {
            return Ok(());
        }
        sleep(Duration::from_millis(200));
    }
    bail!("{message}")
}
fn check_qs_ipc() -> Result<()> {
    cmd(&qs()?, &["-c", "ii", "ipc", "show"])?;
    Ok(())
}

fn qs_alive() -> bool {
    check_qs_ipc().is_ok()
}

// Quickshell can stop answering IPC before it releases the instance lock.
// Both 0.2 and 0.3 print a message for an empty list even in JSON mode.
// A timeout or an unexpected response is never proof of a clean shutdown.
fn qs_stopped(app: &str) -> bool {
    cmd(app, &["-c", "ii", "list", "--json"]).is_ok_and(|output| {
        output
            .lines()
            .any(|line| line.starts_with("No running instances for "))
            || serde_json::from_str::<Vec<serde_json::Value>>(&output)
                .is_ok_and(|instances| instances.is_empty())
    })
}

impl Stack {
    pub fn ii(&self) -> bool {
        self.shell == "ii"
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            matches!(self.shell.as_str(), "ii" | "modular")
                && matches!(self.launcher.as_str(), "rofi" | "wofi" | "fuzzel")
                && matches!(self.bar.as_str(), "none" | "waybar" | "ags" | "eww")
                && matches!(
                    self.background.as_str(),
                    "none" | "awww" | "swww" | "swaybg" | "hyprpaper"
                )
                && matches!(self.notifications.as_str(), "none" | "mako" | "dunst")
                && !self.window.is_empty()
                && self
                    .window
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')),
            "Unknown component or invalid window name"
        );
        Ok(())
    }
    pub fn missing(&self) -> Result<Vec<String>> {
        let mut bins = vec!["hyprctl", "Hyprland", "timeout", "loginctl"];
        let shell;
        let agent;
        let daemon = format!("{}-daemon", self.background);
        if self.ii() {
            shell = qs()?;
            bins.push(&shell);
        } else {
            bins.extend([
                "systemctl",
                "systemd-run",
                "hyprlock",
                self.launcher.as_str(),
                &self.bar,
                &self.background,
                &self.notifications,
            ]);
            if matches!(self.background.as_str(), "swww" | "awww") {
                bins.push(&daemon);
            }
            if self.polkit {
                agent = polkit()?;
                bins.push(&agent);
            }
        }
        Ok(bins
            .into_iter()
            .filter(|b| *b != "none" && executable(b).is_none())
            .map(str::to_owned)
            .collect())
    }
    pub fn require(&self) -> Result<()> {
        let missing = self.missing()?;
        ensure!(missing.is_empty(), "Missing: {}", missing.join(", "));
        Ok(())
    }

    pub fn launcher(&self) -> Result<Command> {
        let app = if self.ii() {
            "fuzzel"
        } else {
            self.launcher.as_str()
        };
        let mut c = Command::new(app);
        if self.ii() {
            return Ok(c);
        }
        let folder = home()?.join(LIVE).join(app);
        let (option, file) = match app {
            "rofi" => ("-config", "config.rasi"),
            "wofi" => ("--conf", "config"),
            _ => ("--config", "fuzzel.ini"),
        };
        if folder.join(file).is_file() {
            c.arg(option).arg(folder.join(file));
        }
        if app == "wofi" && folder.join("style.css").is_file() {
            c.arg("--style").arg(folder.join("style.css"));
        }
        if app != "fuzzel" {
            c.args([if app == "rofi" { "-show" } else { "--show" }, "drun"]);
        }
        Ok(c)
    }

    fn jobs(&self, live: &Path) -> Result<Vec<(&'static str, Vec<String>)>> {
        let mut jobs = vec![];
        let path = |s: &str| live.join(s).display().to_string();
        if self.polkit {
            jobs.push(("polkit", vec![polkit()?]));
        }
        let bg = self.background.as_str();
        let mut wall = match bg {
            "awww" | "swww" => vec![format!("{bg}-daemon"), "--namespace".into(), "rice".into()],
            "swaybg" => vec![
                bg.into(),
                "-i".into(),
                wallpaper(live)?.display().to_string(),
                "-m".into(),
                "fill".into(),
            ],
            "hyprpaper" => vec![bg.into(), "-c".into(), path("hyprpaper.conf")],
            _ => vec![],
        };
        if bg == "awww" {
            wall.push("--no-cache".into());
        }
        if !wall.is_empty() {
            jobs.push(("wall", wall));
        }
        let notify = self.notifications.as_str();
        if notify != "none" {
            let mut job = vec![notify.into()];
            let (flag, config) = if notify == "mako" {
                ("--config", "mako/config")
            } else {
                ("-config", "dunst/dunstrc")
            };
            if live.join(config).is_file() {
                job.extend([flag.into(), path(config)]);
            }
            jobs.push(("notify", job));
        }
        let mut bar = vec![self.bar.clone()];
        match self.bar.as_str() {
            "waybar" => {
                if let Some(conf) = ["waybar/config.jsonc", "waybar/config"]
                    .into_iter()
                    .find(|f| live.join(f).is_file())
                {
                    bar.extend(["-c".into(), path(conf)]);
                }
                if live.join("waybar/style.css").is_file() {
                    bar.extend(["-s".into(), path("waybar/style.css")]);
                }
            }
            "ags" => {
                let f = ["ags/app.ts", "ags/app.js", "ags/app.jsx"]
                    .into_iter()
                    .find(|f| live.join(f).is_file())
                    .context("Missing AGS entry")?;
                bar.extend(["run".into(), path(f)]);
            }
            "eww" => {
                ensure!(live.join("eww/eww.yuck").is_file(), "Missing eww.yuck");
                bar.extend([
                    "--config".into(),
                    path("eww"),
                    "daemon".into(),
                    "--no-daemonize".into(),
                ]);
            }
            _ => return Ok(jobs),
        }
        jobs.push(("bar", bar));
        Ok(jobs)
    }

    pub fn start(&self) -> Result<()> {
        if self.ii() {
            return Ok(());
        }
        self.require()?;
        let live = home()?.join(LIVE);
        let jobs = self.jobs(&live)?;
        for (role, args) in &jobs {
            let id = unit(role)?;
            if running(&id) {
                continue;
            }
            let program = executable(&args[0]).context("Unavailable service")?;
            let mut c = Command::new("timeout");
            c.args([
                "-k",
                "2",
                "20",
                "systemd-run",
                "--user",
                "--quiet",
                "--collect",
                "--service-type=exec",
                "--expand-environment=no",
                "--unit",
                &id,
                "--property=PartOf=graphical-session.target",
                "--property=TimeoutStopSec=5s",
            ]);
            for key in [
                "WAYLAND_DISPLAY",
                "DISPLAY",
                "XDG_CURRENT_DESKTOP",
                "XDG_SESSION_ID",
                "HYPRLAND_INSTANCE_SIGNATURE",
                "PATH",
                "XDG_RUNTIME_DIR",
                "DBUS_SESSION_BUS_ADDRESS",
            ] {
                if env::var_os(key).is_some() {
                    c.arg(format!("--setenv={key}"));
                }
            }
            ensure!(
                c.arg("--")
                    .arg(program)
                    .args(&args[1..])
                    .status()?
                    .success(),
                "Failed to start {id}"
            );
        }
        let bg = self.background.as_str();
        if matches!(bg, "awww" | "swww") {
            wait(
                || cmd(bg, &["query", "--namespace", "rice"]).is_ok(),
                "Wallpaper service unavailable",
            )?;
            cmd(
                bg,
                &[
                    "img",
                    "--namespace",
                    "rice",
                    &wallpaper(&live)?.display().to_string(),
                ],
            )?;
        }
        if self.bar == "eww" {
            let dir = live.join("eww").display().to_string();
            wait(
                || cmd("eww", &["--config", &dir, "ping"]).is_ok(),
                "Eww unavailable",
            )?;
            cmd("eww", &["--config", &dir, "open", &self.window])?;
        }
        sleep(Duration::from_millis(900));
        for (role, _) in jobs {
            let id = unit(role)?;
            ensure!(running(&id), "Service stopped: {id}");
        }
        Ok(())
    }
}

pub fn preflight(old: &Stack, new: &Stack) -> Result<()> {
    new.require()?;
    old.require()?;
    unlocked()?;
    unit("bar")?;
    cmd("hyprctl", &["version"])?;
    if !old.ii() || !new.ii() {
        cmd("systemctl", &["--user", "show", "--property=Version"])?;
    }
    if old.ii() != new.ii() {
        executable("setsid").context("Missing setsid. Install util-linux to switch shells.")?;
    }
    if old.ii() {
        check_qs_ipc()
            .context("Quickshell ii is not responding. Check the running instance and RICE_QS.")?;
    } else if new.ii() {
        // A Qt upgrade can leave an executable on disk that fails to load.
        // Catch this before stopping any working modular services.
        cmd(&qs()?, &["--version"]).context(
            "Cannot run Quickshell. Check the installation or set RICE_QS to a working executable.",
        )?;
    }
    Ok(())
}

pub fn stop(old: &Stack, new: &Stack) -> Result<()> {
    if !old.ii() {
        for role in ["bar", "notify", "wall", "polkit"] {
            let id = unit(role)?;
            if running(&id) {
                cmd("systemctl", &["--user", "stop", &id])?;
            }
        }
    } else if !new.ii() && home()?.join(SHELL).is_file() {
        let app = qs()?;
        if qs_alive() {
            unlocked()?;
            cmd(&app, &["-c", "ii", "kill"])?;
        }
        wait(
            || qs_stopped(&app),
            "Quickshell ii did not release its instance lock",
        )?;
    }
    Ok(())
}

pub fn reload(stack: &Stack) -> Result<()> {
    cmd("hyprctl", &["reload", "config-only"])?;
    sleep(Duration::from_millis(450));
    let errors = cmd("hyprctl", &["configerrors"])?;
    ensure!(
        matches!(errors.to_lowercase().as_str(), "" | "ok" | "no errors"),
        "{errors}"
    );
    if !stack.ii() {
        return stack.start();
    }
    if qs_alive() {
        cmd("touch", &[&home()?.join(SHELL).display().to_string()])?;
    } else {
        let app = qs()?;
        // A scope survives the caller (including a oneshot timer). Unlike a
        // service it does not kill applications launched by the shell when
        // its main process exits. Give each invocation its own scope.
        // Leave Quickshell in foreground mode inside the detached session.
        let mut start = Command::new("timeout");
        start
            .args([
                "-k",
                "2",
                "15",
                "systemd-run",
                "--user",
                "--scope",
                "--quiet",
                "--collect",
                "--expand-environment=no",
                "--property=PartOf=graphical-session.target",
                "--",
                "setsid",
                "--fork",
            ])
            .arg(&app)
            .args(["-n", "-c", "ii"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some(bin) = Path::new(&app).parent().filter(|p| p.is_absolute()) {
            let path = env::join_paths(
                std::iter::once(bin.to_owned())
                    .chain(env::split_paths(&env::var_os("PATH").unwrap_or_default())),
            )?;
            start.env("PATH", path);
        }
        let venv = home()?.join(".local/state/quickshell/.venv");
        if env::var_os("ILLOGICAL_IMPULSE_VIRTUAL_ENV").is_none() && venv.is_dir() {
            start.env("ILLOGICAL_IMPULSE_VIRTUAL_ENV", venv);
        }
        ensure!(
            start.status()?.success(),
            "Cannot start Quickshell in a systemd user scope"
        );
    }
    sleep(Duration::from_millis(650));
    wait(qs_alive, "Quickshell unavailable")
}

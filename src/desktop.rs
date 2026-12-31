use crate::process::run as invoke;
use anyhow::{Result, ensure};
use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use std::{
    env,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Desktop {
    #[default]
    Generic,
    Hyprland,
    Sway,
    I3,
    Niri,
    Qtile,
    Bspwm,
    Awesome,
}

pub fn executable(program: &str) -> Option<PathBuf> {
    let runnable = |p: &PathBuf| {
        p.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    };
    if Path::new(program).is_absolute() {
        let path = PathBuf::from(program);
        return runnable(&path).then_some(path);
    }
    env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .map(|dir| dir.join(program))
        .find(runnable)
}

pub fn installed(program: &str) -> bool {
    executable(program).is_some()
}

pub fn unlocked() -> Result<()> {
    let sid = env::var("XDG_SESSION_ID").unwrap_or_else(|_| "self".into());
    ensure!(
        invoke(
            "loginctl",
            &["show-session", &sid, "-p", "LockedHint", "--value"]
        )? == "no",
        "Unlock the session first"
    );
    Ok(())
}

fn present(key: &str) -> bool {
    env::var_os(key).is_some_and(|s| !s.is_empty())
}
fn named(name: &str) -> bool {
    [
        "XDG_CURRENT_DESKTOP",
        "XDG_SESSION_DESKTOP",
        "DESKTOP_SESSION",
    ]
    .iter()
    .any(|key| {
        env::var(key)
            .unwrap_or_default()
            .split(':')
            .any(|s| s.eq_ignore_ascii_case(name))
    })
}

trait Adapter {
    fn session(&self) -> bool;
    fn program(&self) -> Option<&'static str> {
        None
    }
    fn reload(&self) -> Result<()> {
        Ok(())
    }
    fn description(&self) -> &'static str {
        "files only"
    }
}

struct Files(Option<&'static str>);
impl Adapter for Files {
    fn session(&self) -> bool {
        self.0.is_none_or(named)
    }
}

struct Hyprland;
impl Adapter for Hyprland {
    fn session(&self) -> bool {
        present("HYPRLAND_INSTANCE_SIGNATURE")
    }
    fn program(&self) -> Option<&'static str> {
        Some("hyprctl")
    }
    fn description(&self) -> &'static str {
        "reload and check configerrors"
    }
    fn reload(&self) -> Result<()> {
        invoke("hyprctl", &["reload"])?;
        let errors = invoke("hyprctl", &["configerrors"])?;
        ensure!(
            matches!(errors.to_lowercase().as_str(), "" | "ok" | "no errors"),
            "Hyprland: {errors}"
        );
        Ok(())
    }
}

struct Ipc(&'static str, fn() -> bool);
impl Adapter for Ipc {
    fn session(&self) -> bool {
        (self.1)()
    }
    fn program(&self) -> Option<&'static str> {
        Some(self.0)
    }
    fn description(&self) -> &'static str {
        "IPC reload"
    }
    fn reload(&self) -> Result<()> {
        let text = invoke(self.0, &["reload"])?;
        if text.starts_with('[') {
            let replies: Vec<serde_json::Value> = serde_json::from_str(&text)?;
            ensure!(
                !replies.is_empty() && replies.iter().all(|r| r["success"] == true),
                "Reload rejected: {text}"
            );
        }
        Ok(())
    }
}

struct Niri;
impl Adapter for Niri {
    fn session(&self) -> bool {
        present("NIRI_SOCKET")
    }
    fn program(&self) -> Option<&'static str> {
        Some("niri")
    }
    fn description(&self) -> &'static str {
        "validate, compositor watches configuration"
    }
    fn reload(&self) -> Result<()> {
        invoke("niri", &["validate"])?;
        Ok(())
    }
}

struct Qtile;
impl Adapter for Qtile {
    fn session(&self) -> bool {
        named("qtile") && (present("DISPLAY") || present("WAYLAND_DISPLAY"))
    }
    fn program(&self) -> Option<&'static str> {
        Some("qtile")
    }
    fn description(&self) -> &'static str {
        "Qtile IPC reload_config"
    }
    fn reload(&self) -> Result<()> {
        invoke("qtile", &["cmd-obj", "-o", "cmd", "-f", "reload_config"])?;
        Ok(())
    }
}

impl Desktop {
    fn adapter(self) -> &'static dyn Adapter {
        match self {
            Self::Generic => &Files(None),
            Self::Hyprland => &Hyprland,
            Self::Sway => &Ipc("swaymsg", || present("SWAYSOCK")),
            Self::I3 => &Ipc("i3-msg", || {
                present("DISPLAY") && (named("i3") || present("I3SOCK") && !present("SWAYSOCK"))
            }),
            Self::Niri => &Niri,
            Self::Qtile => &Qtile,
            Self::Bspwm => &Files(Some("bspwm")),
            Self::Awesome => &Files(Some("awesome")),
        }
    }

    pub fn detect() -> Self {
        let mut candidates = Self::value_variants()
            .iter()
            .copied()
            .filter(|d| *d != Self::Generic && d.adapter().session());
        match (candidates.next(), candidates.next()) {
            (Some(wm), None) => wm,
            _ => Self::Generic,
        }
    }

    pub fn description(self) -> &'static str {
        self.adapter().description()
    }

    pub fn missing(self) -> Vec<String> {
        let adapter = self.adapter();
        let mut missing = Vec::new();
        if !adapter.session() {
            missing.push(format!("{self:?} session"));
        }
        if let Some(p) = adapter.program()
            && !installed(p)
        {
            missing.push(p.to_owned());
        }
        missing
    }
    pub fn reload(self) -> Result<()> {
        ensure!(
            self.missing().is_empty(),
            "Missing {:?} session or IPC client",
            self
        );
        self.adapter().reload()
    }
}

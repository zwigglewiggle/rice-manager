use anyhow::{Context, Result, ensure};
use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use std::{env, process::Command};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Desktop {
    #[default]
    Generic,
    Hyprland,
    Sway,
    I3,
}

impl Desktop {
    fn adapter(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::Generic => None,
            Self::Hyprland => Some(("HYPRLAND_INSTANCE_SIGNATURE", "hyprctl")),
            Self::Sway => Some(("SWAYSOCK", "swaymsg")),
            Self::I3 => Some(("DISPLAY", "i3-msg")),
        }
    }

    pub fn missing(self) -> Vec<String> {
        let Some((key, program)) = self.adapter() else {
            return vec![];
        };
        let mut missing = Vec::new();
        if env::var_os(key).is_none_or(|v| v.is_empty()) {
            missing.push(key.into());
        }
        if self == Self::I3
            && env::var_os("I3SOCK").is_none()
            && !env::var("XDG_CURRENT_DESKTOP")
                .unwrap_or_default()
                .split(':')
                .any(|s| s.eq_ignore_ascii_case("i3"))
        {
            missing.push("i3 session".into());
        }
        if !env::split_paths(&env::var_os("PATH").unwrap_or_default())
            .any(|p| p.join(program).is_file())
        {
            missing.push(program.into());
        }
        missing
    }

    pub fn reload(self) -> Result<()> {
        let Some((_, program)) = self.adapter() else {
            return Ok(());
        };
        let out = Command::new(program)
            .arg("reload")
            .output()
            .context("Reload failed")?;
        ensure!(
            out.status.success(),
            "{program}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        if self == Self::Hyprland {
            let result = Command::new(program).arg("configerrors").output()?;
            let errors = String::from_utf8_lossy(&result.stdout);
            ensure!(
                result.status.success() && matches!(errors.trim(), "" | "ok" | "no errors"),
                "Hyprland: {errors}"
            );
        } else if let Ok(serde_json::Value::Array(replies)) = serde_json::from_slice(&out.stdout) {
            ensure!(
                replies.iter().all(|r| r["success"] == true),
                "Reload rejected: {replies:?}"
            );
        }
        Ok(())
    }
}

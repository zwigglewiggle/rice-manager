//! Discover local session helpers without storing machine-specific commands
//! in a profile. User overrides are single executable paths, never shell text.
use super::home;
use crate::desktop::executable;
use anyhow::{Context, Result, ensure};
use std::{env, path::Path};

fn override_path(variable: &str) -> Result<Option<String>> {
    let Some(value) = env::var_os(variable) else {
        return Ok(None);
    };
    let value = value
        .into_string()
        .map_err(|_| anyhow::anyhow!("Invalid {variable}"))?;
    ensure!(
        Path::new(&value).is_absolute()
            && !value.contains(char::is_control)
            && executable(&value).is_some(),
        "{variable} must be an absolute path to an executable file"
    );
    Ok(Some(value))
}

pub fn qs() -> Result<String> {
    if let Some(path) = override_path("RICE_QS")? {
        return Ok(path);
    }
    // Existing ii collections may depend on their bundled Quickshell build.
    let bundled = home()?.join(".local/share/ii57/bin/qs");
    if let Some(path) = bundled.to_str().filter(|p| executable(p).is_some()) {
        return Ok(path.to_owned());
    }
    Ok("qs".into())
}

pub fn polkit() -> Result<String> {
    if let Some(path) = override_path("RICE_POLKIT_AGENT")? {
        return Ok(path);
    }
    [
        "polkit-kde-authentication-agent-1",
        "hyprpolkitagent",
        "lxqt-policykit-agent",
        "polkit-gnome-authentication-agent-1",
        "/usr/lib/polkit-kde-authentication-agent-1",
        "/usr/lib/hyprpolkitagent/hyprpolkitagent",
        "/usr/lib/polkit-gnome/polkit-gnome-authentication-agent-1",
    ]
    .into_iter()
    .find(|app| executable(app).is_some())
    .map(str::to_owned)
    .context("No polkit agent found. Set RICE_POLKIT_AGENT to the installed executable.")
}

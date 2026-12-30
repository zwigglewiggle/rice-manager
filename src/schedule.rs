//! Opt-in per-user scheduling. The same dirty and session checks apply to tick.
use crate::{
    desktop::Desktop,
    hypr::session::cmd,
    maintenance::Batch,
    store::{Store, atomic, read, write},
    transaction::Switch,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{env, fs, os::unix::process::CommandExt, process::Command};

#[derive(Serialize, Deserialize)]
pub struct Plan {
    pub day: String,
    pub night: String,
    pub morning: String,
    pub evening: String,
}

fn valid_clock(time: &str) -> bool {
    let b = time.as_bytes();
    b.len() == 5
        && b[2] == b':'
        && [b[0], b[1], b[3], b[4]].iter().all(u8::is_ascii_digit)
        && &time[..2] < "24"
        && &time[3..] < "60"
}

fn now() -> Result<String> {
    // SAFETY: localtime_r writes one tm to an aligned stack value. Check its
    // return value before reading the output. No shared libc static buffer.
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm = std::mem::MaybeUninit::uninit();
        ensure!(
            !libc::localtime_r(&t, tm.as_mut_ptr()).is_null(),
            "Local clock unavailable"
        );
        let tm = tm.assume_init();
        Ok(format!("{:02}:{:02}", tm.tm_hour, tm.tm_min))
    }
}

impl Plan {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.day != self.night
                && valid_clock(&self.morning)
                && valid_clock(&self.evening)
                && self.morning < self.evening,
            "Choose two profiles and ascending HH:MM times"
        );
        Ok(())
    }
    fn target(&self, clock: &str) -> &str {
        if clock >= self.morning.as_str() && clock < self.evening.as_str() {
            &self.day
        } else {
            &self.night
        }
    }
}

impl Store {
    pub fn edit_schedule(&self, name: &str, new: Option<&str>, batch: &mut Batch) -> Result<()> {
        let file = self.root.join("schedule.json");
        if !file.try_exists()? {
            return Ok(());
        }
        let mut plan: Plan = read(&file)?;
        for n in [&mut plan.day, &mut plan.night] {
            if n == name {
                *n = new
                    .context("Run rice-manager schedule-off before deleting a scheduled profile")?
                    .to_owned();
            }
        }
        batch.set("schedule.json", &plan)
    }
    pub fn schedule(&self, plan: Option<Plan>) -> Result<()> {
        let timer = self.target("systemd/user/rice-day-night.timer")?;
        let service = self.target("systemd/user/rice-day-night.service")?;
        let config = self.root.join("schedule.json");
        let marker = "# Managed by Rice gallery\n";
        let system = |args: &[&str]| cmd("systemctl", &[&["--user"][..], args].concat());
        let name = "rice-day-night.timer";
        for path in [&service, &timer] {
            ensure!(
                !path.try_exists()? || fs::read_to_string(path)?.starts_with(marker),
                "Unmanaged systemd unit"
            );
        }
        let Some(plan) = plan else {
            if timer.exists() {
                system(&["disable", "--now", name])?;
            }
            for file in [service, timer, config] {
                if file.try_exists()? {
                    fs::remove_file(file)?;
                }
            }
            system(&["daemon-reload"])?;
            return Ok(());
        };
        plan.validate()?;
        let day = self.load(&plan.day, true)?;
        let night = self.load(&plan.night, true)?;
        ensure!(
            day.wm == night.wm || [day.wm, night.wm].contains(&Desktop::Generic),
            "Choose compatible desktops"
        );
        let exe = env::current_exe()?;
        let path = exe.to_str().context("Unsupported executable path")?;
        ensure!(!path.contains(char::is_control), "Invalid executable path");
        let path = path
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('%', "%%")
            .replace('$', "$$");
        let mut previous = Vec::new();
        for file in [&service, &timer, &config] {
            previous.push((
                file,
                if file.try_exists()? {
                    Some(fs::read(file)?)
                } else {
                    None
                },
            ));
        }
        let enabled = system(&["is-enabled", name]).is_ok();
        let result = (|| -> Result<()> {
            atomic(&service,format!("{marker}[Unit]\nDescription=Rice profile by local time\n[Service]\nType=oneshot\nExecStart=\"{path}\" tick\n").as_bytes(),0o600)?;
            atomic(&timer,format!("{marker}[Unit]\nDescription=Rice day and night\n[Timer]\nOnCalendar=*-*-* {}:00\nOnCalendar=*-*-* {}:00\nAccuracySec=15s\n[Install]\nWantedBy=timers.target\n",plan.morning,plan.evening).as_bytes(),0o600)?;
            write(&config, &plan)?;
            system(&["daemon-reload"])?;
            system(&["enable", "--now", name])?;
            system(&["restart", name])?;
            Ok(())
        })();
        if result.is_err() {
            if !enabled {
                let _ = system(&["disable", "--now", name]);
            }
            for (file, data) in previous {
                if let Some(bytes) = data {
                    atomic(file, &bytes, 0o600)?;
                } else if file.try_exists()? {
                    fs::remove_file(file)?;
                }
            }
            let _ = system(&["daemon-reload"]);
            if enabled {
                let _ = system(&["restart", name]);
            }
        }
        result
    }

    pub fn tick(&self) -> Result<()> {
        let config = self.root.join("schedule.json");
        if !config.is_file() {
            return Ok(());
        }
        let plan: Plan = read(&config)?;
        plan.validate()?;
        let state = self.state()?;
        let Some(current) = state.active.name.as_deref() else {
            return Ok(());
        };
        let target = plan.target(&now()?);
        if current == target || (current != plan.day && current != plan.night) {
            return Ok(());
        }
        // SAFETY: geteuid has no preconditions or side effects.
        let uid = unsafe { libc::geteuid() }.to_string();
        let sid = cmd("loginctl", &["show-user", &uid, "-p", "Display", "--value"])?;
        if sid.is_empty()
            || cmd(
                "loginctl",
                &["show-session", &sid, "-p", "Active", "--value"],
            )? != "yes"
            || cmd(
                "loginctl",
                &["show-session", &sid, "-p", "LockedHint", "--value"],
            )? != "no"
        {
            return Ok(());
        }
        let wm = self.load(target, false)?.wm;
        if env::var("XDG_SESSION_ID").ok().as_deref() != Some(&sid)
            || (wm == Desktop::Hyprland && env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_none())
        {
            let mut child = Command::new(env::current_exe()?);
            child.arg("tick").env("XDG_SESSION_ID", &sid);
            if wm == Desktop::Hyprland || state.active.session() == Desktop::Hyprland {
                let instances: Vec<serde_json::Value> =
                    serde_json::from_str(&cmd("hyprctl", &["-j", "instances"])?)?;
                if instances.len() != 1 {
                    return Ok(());
                }
                let sig = instances[0]["instance"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .context("Missing instance")?;
                child.env("HYPRLAND_INSTANCE_SIGNATURE", sig).env(
                    "WAYLAND_DISPLAY",
                    instances[0]["wl_socket"]
                        .as_str()
                        .context("Missing socket")?,
                );
            }
            // exec closes the store's O_CLOEXEC lock. Never mutate the process environment.
            return Err(child.exec().into());
        }
        self.apply(Switch::Profile(target.into()), false, false, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clock_edges() {
        let p = Plan {
            day: "a".into(),
            night: "b".into(),
            morning: "07:00".into(),
            evening: "20:00".into(),
        };
        assert!(p.validate().is_ok());
        for v in ["24:00", "23:60", "7:00", "é:90", "3a:12"] {
            assert!(!valid_clock(v));
        }
        assert_eq!(p.target("06:59"), "b");
        assert_eq!(p.target("07:00"), "a");
        assert_eq!(p.target("20:00"), "b");
        assert!(valid_clock(&now().unwrap()));
    }
}

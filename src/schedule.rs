//! Opt-in per-user scheduling. The same dirty and session checks apply to tick.
mod status;
use crate::{
    desktop::Desktop,
    maintenance::Batch,
    process::run as cmd,
    store::{Store, atomic, read, write},
    transaction::{LocalChanges, Switch},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{env, fs, os::unix::process::CommandExt, process::Command};

#[derive(Serialize, Deserialize)]
struct Blocked {
    period: String,
    paths: Vec<String>,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Plan {
    pub day: String,
    pub night: String,
    pub morning: String,
    pub evening: String,
    // The last period in which a scheduled profile was active. The timer polls,
    // so without this a manual switch would be reverted within minutes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    handled: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    blocked: Option<Blocked>,
}

fn valid_clock(time: &str) -> bool {
    let b = time.as_bytes();
    b.len() == 5
        && b[2] == b':'
        && [b[0], b[1], b[3], b[4]].iter().all(u8::is_ascii_digit)
        && &time[..2] < "24"
        && &time[3..] < "60"
}

// Local calendar day and HH:MM.
fn now() -> Result<(i64, String)> {
    // SAFETY: time accepts a null output pointer.
    local_clock(unsafe { libc::time(std::ptr::null_mut()) })
}

fn local_clock(t: libc::time_t) -> Result<(i64, String)> {
    // SAFETY: localtime_r writes one tm to an aligned stack value. Check its
    // return value before reading the output. No shared libc static buffer.
    unsafe {
        let mut tm = std::mem::MaybeUninit::uninit();
        ensure!(
            !libc::localtime_r(&t, tm.as_mut_ptr()).is_null(),
            "Local clock unavailable"
        );
        let mut tm = tm.assume_init();
        let clock = format!("{:02}:{:02}", tm.tm_hour, tm.tm_min);
        // Count local dates as if they were UTC, so DST cannot shift a day.
        Ok((libc::timegm(&mut tm).div_euclid(86_400), clock))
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
    pub fn new(day: String, night: String, morning: String, evening: String) -> Self {
        Self {
            day,
            night,
            morning,
            evening,
            ..Self::default()
        }
    }

    fn includes(&self, name: Option<&str>) -> bool {
        name.is_some_and(|s| s == self.day || s == self.night)
    }

    fn target(&self, clock: &str) -> &str {
        if clock >= self.morning.as_str() && clock < self.evening.as_str() {
            &self.day
        } else {
            &self.night
        }
    }
    // When the clock repeats an hour after a transition, never go back to
    // a period we already left. A new local date still advances normally.
    fn completed(&self, day: i64, clock: &str) -> bool {
        self.handled.as_deref().is_some_and(|last| {
            last == self.period(day, clock)
                || last == format!("{day}-night")
                || (clock < self.morning.as_str() && last == format!("{day}-day"))
        })
    }

    // The night period continues past midnight under the date it began.
    fn period(&self, day: i64, clock: &str) -> String {
        if clock < self.morning.as_str() {
            format!("{}-night", day - 1)
        } else if clock < self.evening.as_str() {
            format!("{day}-day")
        } else {
            format!("{day}-night")
        }
    }
}

const MARKER: &str = "# Managed by Rice gallery\n";
const TIMER: &str = "rice-day-night.timer";
const SERVICE: &str = "rice-day-night.service";

fn system(args: &[&str]) -> Result<String> {
    cmd("systemctl", &[&["--user"][..], args].concat())
}

fn import_session() -> Result<()> {
    // Never call import-environment with an empty list. That would send the
    // complete environment, including secrets, to every future user service.
    let mut args = vec!["import-environment"];
    for key in [
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XAUTHORITY",
        "XDG_CURRENT_DESKTOP",
        "XDG_SESSION_DESKTOP",
        "XDG_SESSION_ID",
        "DESKTOP_SESSION",
        "SWAYSOCK",
        "I3SOCK",
        "NIRI_SOCKET",
        "HYPRLAND_INSTANCE_SIGNATURE",
    ] {
        if env::var_os(key).is_some_and(|s| !s.is_empty()) {
            args.push(key);
        }
    }
    if args.len() > 1 {
        system(&args)?;
    }
    Ok(())
}

fn unit_path(path: &std::path::Path) -> Result<String> {
    let path = path.to_str().context("Unsupported path in systemd unit")?;
    ensure!(
        !path.contains(char::is_control),
        "Invalid path in systemd unit"
    );
    Ok(path
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('%', "%%"))
}

impl Store {
    pub fn session_ready(&self) -> Result<()> {
        if !self.root.join("schedule.json").is_file() {
            return Ok(());
        }
        if !self.managed_timer()? || system(&["is-enabled", TIMER]).is_err() {
            return Ok(());
        }
        import_session()?;
        system(&["start", "--no-block", SERVICE])?;
        Ok(())
    }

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
        let name = TIMER;
        for path in [&service, &timer] {
            ensure!(
                !path.try_exists()? || fs::read_to_string(path)?.starts_with(MARKER),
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
        let path = unit_path(&env::current_exe()?)?.replace('$', "$$");
        let config_home = unit_path(&self.config)?;
        let data_home = unit_path(self.root.parent().context("Store has no parent")?)?;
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
            let service_text = format!(
                "{MARKER}[Unit]
Description=Rice profile by local time
[Service]
Type=oneshot
Environment=\"XDG_CONFIG_HOME={config_home}\" \"XDG_DATA_HOME={data_home}\"
ExecStart=\"{path}\" tick
"
            );
            let timer_text = format!(
                "{MARKER}[Unit]
Description=Rice day and night
[Timer]
OnCalendar=*-*-* {}:00
OnCalendar=*-*-* {}:00
Persistent=true
OnActiveSec=15s
OnUnitInactiveSec=5min
AccuracySec=15s
[Install]
WantedBy=timers.target
",
                plan.morning, plan.evening
            );
            import_session()?;
            atomic(&service, service_text.as_bytes(), 0o600)?;
            atomic(&timer, timer_text.as_bytes(), 0o600)?;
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
        let mut plan: Plan = read(&config)?;
        plan.validate()?;
        let state = self.state()?;
        let Some(current) = state.active.name.as_deref() else {
            return Ok(());
        };
        let (day, clock) = now()?;
        let target = plan.target(&clock).to_owned();
        let period = plan.period(day, &clock);
        if plan.completed(day, &clock) || !plan.includes(Some(current)) {
            return Ok(());
        }
        if current == target {
            plan.handled = Some(period);
            plan.blocked = None;
            return write(&config, &plan);
        }
        let previous = plan.blocked.as_ref().filter(|b| b.period == period);
        if let Some(block) = previous
            && !self.unresolved_paths(block, &state)?.is_empty()
        {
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
        let wm = self.load(&target, false)?.wm;
        let desktop = if wm == Desktop::Generic {
            state.active.session()
        } else {
            wm
        };
        let session = env::var("XDG_SESSION_ID").ok().filter(|s| !s.is_empty());
        if session.as_ref().is_some_and(|id| id != &sid) {
            return Ok(());
        }
        if session.is_none()
            || (desktop == Desktop::Hyprland
                && env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_none_or(|s| s.is_empty()))
        {
            let mut child = Command::new(env::current_exe()?);
            child.arg("tick").env("XDG_SESSION_ID", &sid);
            if desktop == Desktop::Hyprland {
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
        if let Err(error) = self.apply(Switch::Profile(target), false, false, false) {
            let LocalChanges(paths) = error.downcast::<LocalChanges>()?;
            let notify = previous.is_none();
            plan.blocked = Some(Blocked { period, paths });
            write(&config, &plan)?;
            if notify {
                let message = "Local edits paused the timer. Review rice-manager schedule and rice-manager diff.";
                eprintln!("{message}");
                // Notifications are optional. A missing daemon cannot turn a
                // safe pause into a failing timer job. Never send file names.
                if ["DISPLAY", "WAYLAND_DISPLAY"]
                    .iter()
                    .any(|key| env::var_os(key).is_some_and(|v| !v.is_empty()))
                {
                    let _ = crate::process::output(
                        Command::new("notify-send").args(["Rice Manager", message]),
                        std::time::Duration::from_secs(2),
                    );
                }
            }
            return Ok(());
        }
        plan.handled = Some(period);
        plan.blocked = None;
        write(&config, &plan)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn daylight_saving() {
        // Use a private process so TZ cannot affect other tests. The rules
        // reproduce the 2027 transitions in central Europe without tzdata.
        const ZONE: &str = "CET-1CEST,M3.5.0/2,M10.5.0/3";
        if env::var("TZ").as_deref() != Ok(ZONE) {
            let child = Command::new(env::current_exe().unwrap())
                .env("TZ", ZONE)
                .args(["--exact", "schedule::tests::daylight_saving"])
                .output()
                .unwrap();
            assert!(
                child.status.success(),
                "{}",
                String::from_utf8_lossy(&child.stdout)
            );
            assert!(String::from_utf8_lossy(&child.stdout).contains("1 passed"));
            return;
        }
        let mut plan = Plan::new("A".into(), "B".into(), "02:30".into(), "20:00".into());
        // At 01:00 UTC on March 28, the entire 02:00 hour is skipped.
        let spring = 1_806_195_600;
        let (day, before) = local_clock(spring - 1).unwrap();
        assert_eq!(before, "01:59");
        assert_eq!(local_clock(spring).unwrap(), (day, "03:00".into()));
        plan.handled = Some(plan.period(day, &before));
        assert!(!plan.completed(day, "03:00"));
        assert_eq!(plan.target("03:00"), "A");
        // On October 31 the 02:00 hour returns. It must not open another
        // night period or undo a choice made during the first 02:30.
        let autumn = 1_824_944_400;
        let (day, first) = local_clock(autumn - 1800).unwrap();
        assert_eq!(first, "02:30");
        plan.handled = Some(plan.period(day, &first));
        for (elapsed, expected) in [(0, "02:00"), (1800, "02:30"), (3600, "03:00")] {
            let (date, time) = local_clock(autumn + elapsed).unwrap();
            assert_eq!(date, day);
            assert_eq!(time, expected);
            assert!(plan.completed(date, &time));
        }
        assert!(!plan.completed(day, "20:00"));
    }

    #[test]
    fn clock_edges() {
        let p = Plan {
            day: "a".into(),
            night: "b".into(),
            morning: "07:00".into(),
            evening: "20:00".into(),
            ..Default::default()
        };
        assert!(p.validate().is_ok());
        for v in ["24:00", "23:60", "7:00", "é:90", "3a:12"] {
            assert!(!valid_clock(v));
        }
        assert_eq!(p.target("06:59"), "b");
        assert_eq!(p.target("07:00"), "a");
        assert_eq!(p.target("20:00"), "b");
        assert_eq!(p.period(9, "06:59"), "8-night");
        assert_eq!(p.period(8, "20:00"), "8-night");
        assert_eq!(p.period(9, "07:00"), "9-day");
        assert!(valid_clock(&now().unwrap().1));
    }
}

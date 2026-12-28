use super::{
    Collection, Store, create, favorites, home, read,
    session::{self, cmd},
    shot, source, switch, write,
};
use crate::store::atomic;
use anyhow::{Context, Result, bail, ensure};
use clap::Parser;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{env, fs, os::unix::process::CommandExt, process::Command};

impl Collection {
    pub fn tool(&self, store: &Store, args: &[&str]) -> Result<()> {
        let base = source()?;
        let op = args[0];
        if !matches!(op, "doctor" | "favorite" | "check" | "recover") {
            ensure!(
                !base.join("pending").try_exists()?,
                "Run rice-manager recover first"
            );
        }
        match op {
            "undo" | "recover" => {
                switch::restore(op == "recover")?;
                store.clear_previous()?;
            }
            "start" => session::active()?.start()?,
            "launch" => return Err(session::active()?.launcher()?.exec().into()),
            "favorite" => {
                let name = *args.get(1).context("Missing profile name")?;
                ensure!(self.contains(name), "Unknown profile");
                let mut fav = favorites()?;
                if fav.iter().any(|n| n == name) {
                    fav.retain(|n| n != name);
                } else {
                    fav.push(name.into());
                }
                write(&base.join("favorites.json"), &fav)?;
            }
            "capture" | "clear-preview" => {
                let current = session::current()?;
                let name = args.get(1).copied().unwrap_or(&current);
                ensure!(self.contains(name), "Unknown profile");
                let out = shot(name)?;
                if op == "clear-preview" {
                    if out.try_exists()? {
                        fs::remove_file(out)?;
                    }
                    return Ok(());
                }
                ensure!(current == name, "Only capture the active profile");
                session::unlocked()?;
                let monitors: Vec<Value> =
                    serde_json::from_str(&cmd("hyprctl", &["-j", "monitors"])?)?;
                let m = monitors
                    .iter()
                    .find(|m| m["focused"] == true)
                    .context("No focused monitor")?;
                let scale = (1100.0
                    / m["width"]
                        .as_f64()
                        .context("Missing monitor width")?
                        .max(1.0))
                .min(0.7);
                let tmp = tempfile::tempdir()?;
                let path = tmp.path().join("preview.png");
                cmd(
                    "grim",
                    &[
                        "-o",
                        m["name"].as_str().context("No monitor name")?,
                        "-s",
                        &scale.to_string(),
                        path.to_str().context("Invalid path")?,
                    ],
                )?;
                let data = fs::read(path)?;
                ensure!(data.starts_with(b"\x89PNG\r\n\x1a\n"), "Invalid image");
                atomic(&out, &data, 0o600)?;
            }
            "create" | "save" => {
                self.create(store, create::Options::try_parse_from(args)?, op == "save")?
            }
            "schedule" | "schedule-off" => self.schedule(store, args)?,
            "tick" => {
                let file = base.join("day-night.json");
                if !file.try_exists()? {
                    return Ok(());
                }
                let plan: Plan = read(&file)?;
                let current = session::current()?;
                let clock = cmd("date", &["+%H:%M"])?;
                let target = if clock >= plan.morning && clock < plan.evening {
                    &plan.day
                } else {
                    &plan.night
                };
                if current != *target
                    && (current == plan.day || current == plan.night)
                    && session::active()?.ii()
                    && session::qs_alive()
                    && session::unlocked().is_ok()
                {
                    ensure!(
                        session::info(&self.intact(store, target)?)?.stack.ii(),
                        "Expected Quickshell"
                    );
                    self.activate(store, target)?;
                }
            }
            "doctor" | "check" | "list" => {
                for name in self.profiles.keys() {
                    match op {
                        "check" => self.check(store, name)?,
                        "doctor" => println!(
                            "{name}: missing {:?}",
                            session::info(&self.path(store, name))?.stack.missing()?
                        ),
                        _ => println!("{name}"),
                    }
                }
            }
            _ => bail!("Unknown command: {op}"),
        }
        Ok(())
    }

    fn schedule(&self, store: &Store, args: &[&str]) -> Result<()> {
        let folder = home()?.join(".config/systemd/user");
        let timer = folder.join("rice-day-night.timer");
        let service = folder.join("rice-day-night.service");
        let config = source()?.join("day-night.json");
        let marker = "# Managed by Rice gallery\n";
        if args == ["schedule"] {
            if config.try_exists()? {
                println!("{}", fs::read_to_string(config)?);
            } else {
                println!("Disabled");
            }
            return Ok(());
        }
        for path in [&service, &timer] {
            ensure!(
                !path.is_symlink()
                    && (!path.try_exists()? || fs::read_to_string(path)?.starts_with(marker)),
                "Unmanaged systemd unit"
            );
        }
        let system = |args: &[&str]| cmd("systemctl", &[&["--user"][..], args].concat());
        let name = "rice-day-night.timer";
        if args[0] == "schedule-off" {
            if !config.try_exists()? {
                return Ok(());
            }
            system(&["disable", "--now", name])?;
            for file in [service, timer, config] {
                if file.try_exists()? {
                    fs::remove_file(file)?;
                }
            }
            system(&["daemon-reload"])?;
            return Ok(());
        }
        let plan = Plan::try_parse_from(args)?;
        ensure!(
            plan.day != plan.night
                && valid_clock(&plan.morning)
                && valid_clock(&plan.evening)
                && plan.morning < plan.evening,
            "Choose two profiles and ascending HH:MM times"
        );
        for n in [&plan.day, &plan.night] {
            self.check(store, n)?;
            ensure!(
                session::info(&self.path(store, n))?.stack.ii(),
                "Only Quickshell ii profiles can be scheduled"
            );
        }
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
        let was_enabled = system(&["is-enabled", name]).is_ok();
        let result = (|| -> Result<()> {
            atomic(&service,format!("{marker}[Unit]\nDescription=Rice profile by local time\n[Service]\nType=oneshot\nExecStart=%h/.local/bin/rice-manager tick\n").as_bytes(),0o600)?;
            atomic(&timer,format!("{marker}[Unit]\nDescription=Rice day and night\n[Timer]\nOnCalendar=*-*-* {}:00\nOnCalendar=*-*-* {}:00\nAccuracySec=15s\n[Install]\nWantedBy=timers.target\n",plan.morning,plan.evening).as_bytes(),0o600)?;
            write(&config, &plan)?;
            system(&["daemon-reload"])?;
            system(&["enable", "--now", name])?;
            system(&["restart", name])?;
            Ok(())
        })();
        if result.is_err() {
            if !was_enabled {
                let _ = system(&["disable", "--now", name]);
            }
            for (path, data) in previous {
                if let Some(bytes) = data {
                    atomic(path, &bytes, 0o600)?;
                } else if path.try_exists()? {
                    fs::remove_file(path)?;
                }
            }
            let _ = system(&["daemon-reload"]);
            if was_enabled {
                let _ = system(&["restart", name]);
            }
        }
        result
    }
}

fn valid_clock(time: &str) -> bool {
    let b = time.as_bytes();
    b.len() == 5
        && b[2] == b':'
        && [b[0], b[1], b[3], b[4]].iter().all(u8::is_ascii_digit)
        && &time[..2] < "24"
        && &time[3..] < "60"
}

#[derive(Parser, Serialize, Deserialize)]
struct Plan {
    #[arg(long)]
    day: String,
    #[arg(long)]
    night: String,
    #[arg(long = "day-at", default_value = "07:00")]
    morning: String,
    #[arg(long = "night-at", default_value = "20:00")]
    evening: String,
}

// Resolve the active session before taking the store lock. Never switch an
// ambiguous session or inherit an unrelated compositor from a timer.
pub fn tick() -> Result<()> {
    if !source()?.join("day-night.json").try_exists()? {
        return Ok(());
    }
    let instances: Vec<Value> = serde_json::from_str(&cmd("hyprctl", &["-j", "instances"])?)?;
    if instances.len() != 1 {
        return Ok(());
    }
    let sid = cmd(
        "loginctl",
        &[
            "show-user",
            &cmd("id", &["-u"])?,
            "-p",
            "Display",
            "--value",
        ],
    )?;
    if sid.is_empty()
        || cmd(
            "loginctl",
            &["show-session", &sid, "-p", "Active", "--value"],
        )? != "yes"
    {
        return Ok(());
    }
    let mut c = Command::new(env::current_exe()?);
    c.args(["full", "tick"])
        .env("XDG_SESSION_ID", sid)
        .env(
            "HYPRLAND_INSTANCE_SIGNATURE",
            instances[0]["instance"].as_str().context("No instance")?,
        )
        .env(
            "WAYLAND_DISPLAY",
            instances[0]["wl_socket"].as_str().context("No socket")?,
        );
    Err(c.exec().into())
}

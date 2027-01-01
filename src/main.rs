mod bundle;
mod desktop;
mod hypr;
mod integrity;
mod maintenance;
mod process;
mod profiles;
mod reload;
mod schedule;
mod store;
mod transaction;

use anyhow::{Context, Result, bail, ensure};
use clap::{Parser, Subcommand, ValueEnum};
use desktop::Desktop;
use reload::{App, Backend};
use serde_json::json;
use std::{env, fs, os::unix::process::CommandExt, path::PathBuf, process::Command};
use store::{Profile, Store};
use transaction::Switch;

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// Structured reports for list, catalog, inspect, community, plan, diff, gc and doctor.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    action: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Snapshot files or directories under XDG_CONFIG_HOME.
    Save {
        name: String,
        #[arg(long)]
        wm: Option<Desktop>,
        /// Apply over the active desktop. Defaults to a portable, generic profile.
        #[arg(long)]
        overlay: bool,
        #[arg(long = "require")]
        requires: Vec<String>,
        #[arg(long = "exclude")]
        excludes: Vec<String>,
        #[arg(long = "reload", value_delimiter = ',')]
        apps: Vec<App>,
        #[arg(long)]
        wallpaper: Option<PathBuf>,
        #[arg(long, alias = "wallpaper-backend", default_value = "none")]
        backend: Backend,
        #[arg(long, value_delimiter = ',', conflicts_with = "palette_file")]
        palette: Vec<String>,
        #[arg(long)]
        palette_file: Option<PathBuf>,
        #[arg(long)]
        vim: Option<PathBuf>,
        #[arg(long, conflicts_with = "capture")]
        preview: Option<PathBuf>,
        #[arg(long)]
        capture: bool,
        #[arg(required = true)]
        files: Vec<String>,
    },
    /// Migrate trusted full Hyprland profiles to the native store once.
    #[command(alias = "import-rice")]
    Migrate {
        /// Check the entire migration in a temporary directory.
        #[arg(long)]
        dry_run: bool,
        #[arg(long, conflicts_with = "dry_run")]
        reviewed: Option<String>,
    },
    /// Compatibility commands for trusted full Hyprland sessions.
    #[command(trailing_var_arg = true, alias = "legacy")]
    Full {
        #[arg(required = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Inspect a portable folder without installing it.
    Inspect {
        folder: PathBuf,
    },
    /// Register a verified portable bundle without activating it.
    Import {
        folder: PathBuf,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        reviewed: Option<String>,
    },
    /// Write a new portable folder. Full profiles require explicit --file selection.
    Export {
        name: String,
        folder: PathBuf,
        #[arg(long = "file")]
        files: Vec<String>,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        reviewed: Option<String>,
    },
    /// Browse installed community bundles without applying anything.
    Community,
    Detect,
    Doctor,
    List,
    Catalog,
    /// Cycle to the next compatible base profile, skipping overlays.
    Next {
        #[arg(long)]
        force: bool,
    },
    /// Cycle to the previous compatible base profile, skipping overlays.
    Prev {
        #[arg(long)]
        force: bool,
    },
    /// Verify a profile or the whole store, including backups and recovery data.
    Check {
        name: Option<String>,
    },
    Favorite {
        name: String,
    },
    /// Show affected files and local changes without changing the session.
    #[command(group=clap::ArgGroup::new("target").required(true).args(["name","undo","reset","restore","clear_overlay"]))]
    Plan {
        name: Option<String>,
        #[arg(long)]
        undo: bool,
        #[arg(long)]
        reset: bool,
        #[arg(long)]
        clear_overlay: bool,
        #[arg(long)]
        restore: Option<String>,
    },
    /// Apply a profile. --force saves a rescue backup before discarding changes.
    Use {
        name: String,
        #[arg(long)]
        force: bool,
        #[arg(long)]
        reviewed: Option<String>,
    },
    Undo {
        #[arg(long)]
        force: bool,
        #[arg(long)]
        reviewed: Option<String>,
    },
    /// Remove the active overlay and keep its underlying desktop.
    ClearOverlay {
        #[arg(long)]
        force: bool,
        #[arg(long)]
        reviewed: Option<String>,
    },
    Reset {
        #[arg(long)]
        force: bool,
        #[arg(long)]
        reviewed: Option<String>,
    },
    /// Restore an interrupted transaction. Use --files-only from a TTY.
    Recover {
        #[arg(long)]
        files_only: bool,
    },
    Diff {
        name: Option<String>,
        #[arg(long)]
        text: bool,
    },
    Update {
        name: Option<String>,
    },
    Delete {
        name: String,
        #[arg(long)]
        force: bool,
    },
    Rename {
        old: String,
        new: String,
    },
    Backup {
        name: Option<String>,
    },
    /// List backups or preview cleanup of automatically created rescue backups.
    Backups {
        #[arg(long)]
        keep_rescues: Option<usize>,
        #[arg(long, requires = "keep_rescues")]
        prune: bool,
    },
    Restore {
        name: String,
        #[arg(long)]
        force: bool,
        #[arg(long)]
        reviewed: Option<String>,
    },
    ForgetBackup {
        name: String,
    },
    /// Show unreferenced objects. Only --prune removes data.
    Gc {
        #[arg(long, conflicts_with = "prune")]
        dry_run: bool,
        #[arg(long)]
        prune: bool,
    },
    Capture {
        name: Option<String>,
    },
    ClearPreview {
        name: Option<String>,
    },
    /// Change the stored preview without switching.
    SetPreview {
        name: String,
        path: PathBuf,
    },
    /// View or configure a user timer for two profiles.
    Schedule {
        #[arg(long, requires = "night")]
        day: Option<String>,
        #[arg(long, requires = "day")]
        night: Option<String>,
        #[arg(long, default_value = "07:00")]
        day_at: String,
        #[arg(long, default_value = "20:00")]
        night_at: String,
    },
    ScheduleOff,
    /// Refresh the scheduled desktop's IPC environment at graphical login.
    SessionReady,
    #[command(hide = true)]
    Tick,
    /// Open the optional Qt gallery.
    #[command(alias = "preview", alias = "quick")]
    Menu {
        name: Option<String>,
    },
}

fn main() -> Result<()> {
    let mut args: Vec<_> = env::args().collect();
    if args.len() == 1 {
        args.push("menu".into());
    }
    if matches!(args[1].as_str(), "start" | "launch" | "create")
        || (std::path::Path::new(&args[0])
            .file_name()
            .is_some_and(|x| x == "rice")
            && args[1] == "save"
            && (args.len() == 3 || args.get(3).is_some_and(|s| s == "--vim")))
    {
        args.insert(1, "full".into());
    }
    if args[1] == "full"
        && args.get(2).is_some_and(|s| {
            matches!(
                s.as_str(),
                "tick"
                    | "list"
                    | "undo"
                    | "check"
                    | "recover"
                    | "favorite"
                    | "doctor"
                    | "schedule"
                    | "schedule-off"
                    | "clear-preview"
                    | "capture"
            )
        })
    {
        args.remove(1);
    }
    let Cli {
        action,
        json: structured,
    } = Cli::parse_from(args);
    use Action::*;
    if let Menu { name } = action {
        let gui = env::current_exe()?.with_file_name("rice-gallery");
        return Err(Command::new(gui).args(name).exec().into());
    }
    if matches!(action, Detect) {
        println!(
            "{}",
            Desktop::detect().to_possible_value().unwrap().get_name()
        );
        return Ok(());
    }
    let readonly = matches!(
        action,
        Inspect { .. }
            | Migrate { dry_run: true, .. }
            | Community
            | Doctor
            | List
            | Catalog
            | Check { .. }
            | Plan { .. }
            | Diff { .. }
            | Backups { prune: false, .. }
            | Gc { prune: false, .. }
            | Export { .. }
            | Schedule { day: None, .. }
            | SessionReady
    );
    let manual_switch = matches!(
        action,
        Use { .. }
            | Next { .. }
            | Prev { .. }
            | Undo { .. }
            | ClearOverlay { .. }
            | Restore { .. }
            | Reset { .. }
    );
    let store = Store::open(readonly)?;
    if !readonly && !matches!(action, Recover { .. }) {
        store.idle()?;
    }
    let current = || store.state()?.active.name.context("No active profile");
    let list = |values: Vec<String>| {
        if structured {
            println!("{}", json!(values));
        } else {
            for item in values {
                println!("{item}");
            }
        }
    };
    match action {
        Migrate { dry_run, reviewed } => store.migrate(dry_run, structured, reviewed.as_deref())?,
        Full { args } => match args[0].as_str() {
            "create" | "save" => store.create(
                hypr::create::Options::try_parse_from(&args)?,
                args[0] == "save",
            )?,
            "start" => store.stack()?.start()?,
            "launch" => return Err(store.stack()?.launcher()?.exec().into()),
            _ => bail!("Unknown full command"),
        },
        Inspect { folder } => bundle::inspect(&store, &folder, structured)?,
        Import {
            folder,
            name,
            reviewed,
        } => bundle::import(&store, &folder, name, reviewed)?,
        Export {
            name,
            folder,
            files,
            dry_run,
            reviewed,
        } => bundle::export(
            &store,
            &name,
            &folder,
            files,
            dry_run,
            structured,
            reviewed.as_deref(),
        )?,
        Community => {
            let items = bundle::community(&store)?;
            if structured {
                println!("{items}");
            } else {
                for row in items.as_array().unwrap() {
                    println!(
                        "{}  {}",
                        row["name"].as_str().unwrap(),
                        row["folder"].as_str().unwrap()
                    );
                }
            }
        }
        Doctor => {
            let mut rows = vec![];
            for wm in Desktop::value_variants() {
                rows.push(json!({"wm":wm,"mode":wm.description(),"missing":wm.missing()}));
            }
            let mut profiles = vec![];
            for name in store.names()? {
                match store.load(&name, true) {
                    Ok(p) => profiles.push(json!({"name":name,"missing":p.missing()})),
                    Err(e) => profiles.push(json!({"name":name,"error":format!("{e:#}")})),
                }
            }
            if structured {
                println!(
                    "{}",
                    json!({"root":store.root,"detected":Desktop::detect(),"desktops":rows,"profiles":profiles,
                "pending":store.root.join("pending.json").exists()||store.legacy_pending()?})
                );
            } else {
                println!(
                    "Store: {}\nDetected: {:?}",
                    store.root.display(),
                    Desktop::detect()
                );
                for row in rows {
                    println!(
                        "{} ({}): missing {}",
                        row["wm"], row["mode"], row["missing"]
                    );
                }
                for row in profiles {
                    println!("{row}");
                }
                if store.migration_available()? {
                    println!("Legacy collection found. Run rice-manager migrate.");
                }
            }
        }
        List => list(store.names()?),
        Backups {
            keep_rescues: Some(count),
            prune,
        } => store.retain_rescues(count, prune, structured)?,
        Backups { .. } => list(store.backup_names()?),
        Catalog => {
            let mut data = store.catalog()?;
            data["detected"] = json!(Desktop::detect());
            data["desktops"] = json!(Desktop::value_variants());
            data["apps"] = json!(App::value_variants());
            data["backends"] = json!(Backend::value_variants());
            println!("{data}");
        }
        Check { name } => store.check(name, structured)?,
        Save {
            name,
            wm,
            overlay,
            files,
            preview,
            requires,
            excludes,
            apps,
            wallpaper,
            backend,
            palette,
            palette_file,
            capture,
            vim,
        } => {
            let wm = wm.unwrap_or_else(|| {
                if overlay {
                    Desktop::Generic
                } else {
                    Desktop::detect()
                }
            });
            let mut p = Profile::new(wm, files);
            p.overlay = overlay;
            p.excludes = excludes;
            p.requires = requires;
            let load = |path: Option<PathBuf>| path.map(|f| store.put(&fs::read(f)?)).transpose();
            p.preview = if capture {
                Some(store.put(&store.capture_screen()?)?)
            } else {
                load(preview)?
            };
            ensure!(
                backend == Backend::None || wallpaper.is_some(),
                "Specify --wallpaper"
            );
            p.effects.wallpaper = load(wallpaper)?;
            p.effects.vim = load(vim)?;
            p.effects.apps = apps;
            p.effects.backend = backend;
            p.effects.palette = match palette_file {
                Some(path) => store.palette_file(&path)?,
                None => palette,
            };
            reload::validate_palette(&p.effects.palette)?;
            store.save(&name, p)?;
        }
        Favorite { name } => store.favorite(name)?,
        Plan {
            name,
            undo,
            reset,
            clear_overlay,
            restore,
        } => {
            let switch = if undo {
                Switch::Undo
            } else if clear_overlay {
                Switch::ClearOverlay
            } else if reset {
                Switch::Reset
            } else if let Some(id) = restore {
                Switch::Restore(id)
            } else {
                Switch::Profile(name.unwrap())
            };
            store.apply(switch, true, false, structured)?;
        }
        Next { force } | Prev { force } => {
            let name = store.cycle_target(matches!(action, Next { .. }))?;
            store.apply(Switch::Profile(name), false, force, false)?;
        }
        Use {
            name,
            force,
            reviewed,
        } => store.apply_reviewed(
            Switch::Profile(name),
            false,
            force,
            false,
            reviewed.as_deref(),
        )?,
        Undo { force, reviewed } => {
            store.apply_reviewed(Switch::Undo, false, force, false, reviewed.as_deref())?
        }
        ClearOverlay { force, reviewed } => store.apply_reviewed(
            Switch::ClearOverlay,
            false,
            force,
            false,
            reviewed.as_deref(),
        )?,
        Reset { force, reviewed } => {
            store.apply_reviewed(Switch::Reset, false, force, false, reviewed.as_deref())?
        }
        Restore {
            name,
            force,
            reviewed,
        } => store.apply_reviewed(
            Switch::Restore(name),
            false,
            force,
            false,
            reviewed.as_deref(),
        )?,
        Recover { files_only } => store.recover(files_only)?,
        Diff { name, text } => store.diff(name, text, structured)?,
        Update { name } => store.update(&name.map_or_else(current, Ok)?)?,
        Delete { name, force } => store.rename_or_delete(&name, None, force)?,
        Rename { old, new } => store.rename_or_delete(&old, Some(&new), false)?,
        Backup { name } => store.backup(name)?,
        ForgetBackup { name } => store.forget_backup(&name)?,
        Gc { prune, .. } => store.gc(prune, structured)?,
        Capture { name } => store.set_capture(name, false)?,
        ClearPreview { name } => store.set_capture(name, true)?,
        SetPreview { name, path } => store.preview(&name, Some(&path))?,
        Schedule {
            day,
            night,
            day_at,
            night_at,
        } => {
            if let (Some(day), Some(night)) = (day, night) {
                store.schedule(Some(schedule::Plan::new(day, night, day_at, night_at)))?;
                if structured {
                    println!("{}", store.schedule_report(&store.state()?, None));
                } else {
                    println!(
                        "Timer enabled. Add rice-manager session-ready to your desktop's autostart to refresh the session at login."
                    );
                }
            } else {
                let info = store.schedule_report(&store.state()?, None);
                if info.is_null() && !structured {
                    println!("Disabled");
                } else {
                    println!("{info}");
                }
            }
        }
        ScheduleOff => store.schedule(None)?,
        SessionReady => store.session_ready()?,
        Tick => store.tick()?,
        Menu { .. } | Detect => unreachable!(),
    }
    if manual_switch && let Err(error) = store.record_manual_choice() {
        eprintln!("Profile changed, but the timer could not record your choice: {error:#}");
    }
    Ok(())
}

mod collection;
mod desktop;
mod store;
mod transaction;

use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand};
use collection::Collection;
use desktop::Desktop;
use std::{env, path::PathBuf, process::Command};
use store::Store;
use transaction::Switch;

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    action: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Save selected files relative to XDG_CONFIG_HOME under a fresh name.
    Save {
        name: String,
        #[arg(long, value_enum)]
        wm: Desktop,
        #[arg(long)]
        preview: Option<PathBuf>,
        #[arg(required = true)]
        files: Vec<String>,
    },
    /// Import verified snapshots from the trusted ~/.local/bin/rice installation.
    ImportRice,
    /// Run an installed Rice command (e.g. create, schedule, launch, capture).
    #[command(trailing_var_arg = true)]
    Legacy {
        #[arg(required = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    Doctor,
    Next,
    Prev,
    List,
    Catalog,
    Check {
        name: String,
    },
    Favorite {
        name: String,
    },
    /// Show affected files without changing the session.
    Plan {
        name: String,
    },
    /// Replace the selected files and reload the desktop.
    Use {
        name: String,
    },
    Undo,
    /// Restore the files from before the first profile was applied.
    Reset,
    /// Restore the snapshot from an interrupted transaction.
    Recover,
    /// Open the optional Qt gallery.
    #[command(alias = "preview")]
    Menu {
        name: Option<String>,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    if let Action::Menu { name } = cli.action {
        let gui = env::current_exe()?.with_file_name("rice-gallery");
        ensure!(
            Command::new(gui).args(name).status()?.success(),
            "Gallery failed"
        );
        return Ok(());
    }
    let store = Store::open()?;
    if matches!(cli.action, Action::ImportRice) {
        return Collection::import(&store);
    }
    let collection = Collection::open(&store)?;
    let catalog = || {
        let native = store.catalog()?;
        match &collection {
            Some(c) => c.catalog(&store, native),
            None => Ok(native),
        }
    };
    let mut action = cli.action;
    if matches!(action, Action::Next | Action::Prev) {
        let data = catalog()?;
        let items = data["items"].as_array().context("Invalid catalog")?;
        let imported = collection.is_some() && store.state()?.active.name.is_none();
        let names: Vec<&str> = items
            .iter()
            .filter(|r| (r["imported"] == true) == imported)
            .filter_map(|r| r["name"].as_str())
            .collect();
        ensure!(!names.is_empty(), "No profiles");
        let forward = matches!(action, Action::Next);
        let index = match names.iter().position(|n| data["current"] == *n) {
            Some(i) if forward => (i + 1) % names.len(),
            Some(i) => (i + names.len() - 1) % names.len(),
            None if forward => 0,
            None => names.len() - 1,
        };
        action = Action::Use {
            name: names[index].to_string(),
        };
    }
    if let Some(c) = &collection {
        match &action {
            Action::Save { name, .. } => ensure!(!c.contains(name), "Name already imported"),
            Action::Check { name } if c.contains(name) => return c.check(&store, name),
            Action::Favorite { name } if c.contains(name) => return c.run(&["favorite", name]),
            Action::Plan { name } | Action::Use { name } if c.contains(name) => {
                store.idle()?;
                if matches!(action, Action::Plan { .. }) {
                    c.check(&store, name)?;
                    println!(
                        "Hyprland · {name}\nFull profile including shell, wallpaper, applications and lock screen. Previous session saved for undo."
                    );
                    return Ok(());
                }
                return c.activate(&store, name);
            }
            Action::Undo if store.state()?.undo.is_none() => {
                store.idle()?;
                return c.run(&["undo"]);
            }
            Action::Recover if !store.root.join("pending.json").try_exists()? => {
                store.idle()?;
                return c.run(&["recover"]);
            }
            Action::Legacy { args } => {
                store.idle()?;
                let argv: Vec<_> = args.iter().map(String::as_str).collect();
                ensure!(
                    matches!(
                        argv[0],
                        "create"
                            | "save"
                            | "doctor"
                            | "schedule"
                            | "schedule-off"
                            | "launch"
                            | "start"
                            | "capture"
                            | "clear-preview"
                            | "tick"
                            | "list"
                            | "check"
                    ),
                    "Use the standard rice-manager command for profile switching"
                );
                if matches!(argv[0], "save" | "create") {
                    ensure!(
                        argv.len() > 1 && !store.manifest(argv[1])?.try_exists()?,
                        "Specify a new, distinct name"
                    );
                }
                c.run(&argv)?;
                if matches!(argv[0], "create" | "save") {
                    Collection::import(&store)?;
                }
                return Ok(());
            }
            _ => {}
        }
    }
    match action {
        Action::Doctor => {
            println!("Store: {}", store.root.display());
            for wm in [
                Desktop::Hyprland,
                Desktop::Sway,
                Desktop::I3,
                Desktop::Generic,
            ] {
                println!("{wm:?} missing: {:?}", wm.missing());
            }
            if let Some(c) = collection {
                c.run(&["doctor"])?;
            }
        }
        Action::Legacy { .. } => anyhow::bail!("Run import-rice first"),
        Action::List => {
            for row in catalog()?["items"].as_array().context("Invalid catalog")? {
                println!("{}", row["name"].as_str().context("Missing name")?);
            }
        }
        Action::Next | Action::Prev | Action::ImportRice => unreachable!(),
        Action::Save {
            name,
            wm,
            files,
            preview,
        } => store.save(name, wm, files, preview)?,
        Action::Check { name } => {
            store.load(&name, true)?;
            println!("{name} OK");
        }
        Action::Catalog => println!("{}", catalog()?),
        Action::Favorite { name } => store.favorite(name)?,
        Action::Plan { name } => store.apply(Switch::Profile(name), true)?,
        Action::Use { name } => store.apply(Switch::Profile(name), false)?,
        Action::Undo => store.apply(Switch::Undo, false)?,
        Action::Reset => store.apply(Switch::Reset, false)?,
        Action::Recover => store.recover()?,
        Action::Menu { .. } => unreachable!(),
    }
    Ok(())
}

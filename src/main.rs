mod bundle;
mod collection;
mod desktop;
mod store;
mod transaction;

use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand, ValueEnum};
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
        wm: Option<Desktop>,
        #[arg(long = "require")]
        requires: Vec<String>,
        #[arg(long)]
        preview: Option<PathBuf>,
        #[arg(required = true)]
        files: Vec<String>,
    },
    /// Import trusted local Hyprland profiles.
    ImportRice,
    /// Full Hyprland profile tools (save, create, schedule, launch, capture).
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
    },
    /// Write a new portable folder. Full profiles require explicit --file selection.
    Export {
        name: String,
        folder: PathBuf,
        #[arg(long = "file")]
        files: Vec<String>,
    },
    /// Print the detected desktop or generic for unknown and ambiguous sessions.
    Detect,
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
    let mut args: Vec<_> = env::args().collect();
    let compat = std::path::Path::new(&args[0])
        .file_name()
        .is_some_and(|x| x == "rice");
    if args.len() == 1 {
        args.push("menu".into());
    }
    if args[1] == "tick" {
        return collection::tools::tick();
    }
    if args[1] == "quick" {
        args[1] = "menu".into();
    }
    if matches!(
        args[1].as_str(),
        "start" | "launch" | "create" | "schedule" | "schedule-off" | "capture" | "clear-preview"
    ) || compat && (args[1] == "save" || args[1] == "check" && args.len() == 2)
    {
        args.insert(1, "full".into());
    }
    let cli = Cli::parse_from(args);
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
        let _lock = collection::lock()?;
        return Collection::import(&store);
    }
    let collection = Collection::open(&store)?;
    let _lock = collection
        .as_ref()
        .map(|_| collection::lock())
        .transpose()?;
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
            Action::Favorite { name } if c.contains(name) => {
                return c.tool(&store, &["favorite", name]);
            }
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
                return c.tool(&store, &["undo"]);
            }
            Action::Recover if !store.root.join("pending.json").try_exists()? => {
                store.idle()?;
                return c.tool(&store, &["recover"]);
            }
            Action::Full { args } => {
                store.idle()?;
                let argv: Vec<_> = args.iter().map(String::as_str).collect();
                return c.tool(&store, &argv);
            }
            _ => {}
        }
    }
    match action {
        Action::Detect => println!(
            "{}",
            Desktop::detect().to_possible_value().unwrap().get_name()
        ),
        Action::Inspect { folder } => bundle::inspect(&store, &folder)?,
        Action::Import { folder, name } => {
            bundle::import(&store, collection.as_ref(), &folder, name)?
        }
        Action::Export {
            name,
            folder,
            files,
        } => bundle::export(&store, collection.as_ref(), &name, &folder, files)?,
        Action::Doctor => {
            println!("Store: {}", store.root.display());
            println!("Detected: {:?}", Desktop::detect());
            for wm in Desktop::value_variants() {
                println!("{wm:?} missing: {:?}", wm.missing());
            }
            if let Some(c) = collection {
                c.tool(&store, &["doctor"])?;
            }
        }
        Action::Full { .. } => anyhow::bail!("Run import-rice first"),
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
            requires,
        } => store.save(
            name,
            wm.unwrap_or_else(Desktop::detect),
            files,
            preview,
            requires,
        )?,
        Action::Check { name } => {
            store.load(&name, true)?;
            println!("{name} OK");
        }
        Action::Catalog => {
            let mut data = catalog()?;
            data["detected"] = serde_json::json!(Desktop::detect());
            data["desktops"] = serde_json::json!(Desktop::value_variants());
            println!("{data}");
        }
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

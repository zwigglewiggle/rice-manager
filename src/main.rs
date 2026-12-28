mod desktop;
mod store;
mod transaction;

use anyhow::{Result, ensure};
use clap::{Parser, Subcommand};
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
    match cli.action {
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
        Action::List => {
            for name in store.names()? {
                println!("{name}");
            }
        }
        Action::Catalog => println!("{}", store.catalog()?),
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

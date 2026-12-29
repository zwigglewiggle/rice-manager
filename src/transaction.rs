use crate::{
    desktop::Desktop,
    store::{Blob, Store, read, write},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File},
};

type Snapshot = BTreeMap<String, Option<Blob>>;

#[derive(Default, Serialize, Deserialize, Clone)]
pub struct Active {
    pub name: Option<String>,
    wm: Desktop,
    // Preserve the original value across switches that share a file.
    originals: Snapshot,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Change {
    target: Active,
    files: Snapshot,
    reload: Desktop,
}

#[derive(Default, Serialize, Deserialize, Clone)]
pub struct State {
    pub active: Active,
    pub undo: Option<Change>,
}

#[derive(Serialize, Deserialize)]
struct Pending {
    state: State,
    rollback: Change,
}

pub enum Switch {
    Profile(String),
    Reset,
    Undo,
}

impl Store {
    pub fn state(&self) -> Result<State> {
        let path = self.root.join("state.json");
        if path.try_exists()? {
            read(&path)
        } else {
            Ok(State::default())
        }
    }

    fn finish(&self, state: &State) -> Result<()> {
        write(&self.root.join("state.json"), state)?;
        fs::remove_file(self.root.join("pending.json"))?;
        File::open(&self.root)?.sync_all()?;
        Ok(())
    }

    fn execute(&self, change: &Change) -> Result<()> {
        for (key, b) in &change.files {
            self.restore(key, b.as_ref())
                .with_context(|| format!("Restoring {key}"))?;
        }
        change.reload.reload()
    }

    pub fn recover(&self) -> Result<()> {
        let pending: Pending = read(&self.root.join("pending.json"))?;
        self.execute(&pending.rollback)?;
        self.finish(&pending.state)
    }

    pub fn apply(&self, switch: Switch, plan: bool) -> Result<()> {
        let journal = self.root.join("pending.json");
        ensure!(
            !journal.try_exists()?,
            "Interrupted switch. Run rice-manager recover"
        );
        let state = self.state()?;
        let active = &state.active;
        let mut next = match switch {
            Switch::Reset => {
                ensure!(active.name.is_some(), "No profile is active");
                Change {
                    target: Active::default(),
                    files: active.originals.clone(),
                    reload: active.wm,
                }
            }
            Switch::Profile(name) => {
                let profile = self.load(&name, true)?;
                let wm = profile.wm;
                // Restore files that belong only to the outgoing profile.
                let mut files = active.originals.clone();
                for (key, blob) in profile.files {
                    files.insert(key, Some(blob));
                }
                let reload = if wm == Desktop::Generic {
                    active.wm
                } else {
                    wm
                };
                ensure!(
                    active.wm == Desktop::Generic || active.wm == reload,
                    "Run rice-manager reset in the previous session first"
                );
                Change {
                    target: Active {
                        name: Some(name),
                        wm,
                        originals: Snapshot::new(),
                    },
                    files,
                    reload,
                }
            }
            Switch::Undo => state.undo.clone().context("Nothing to undo")?,
        };
        let mut missing = next.reload.missing();
        if let Some(name) = &next.target.name {
            let profile = self.load(name, false)?;
            for item in profile.missing() {
                if !missing.contains(&item) {
                    missing.push(item);
                }
            }
        }
        for key in next.files.keys() {
            self.target(key)?;
            println!("{key}");
        }
        println!("Reload: {:?} ({})", next.reload, next.reload.description());
        if plan {
            println!("Missing: {missing:?}");
            return Ok(());
        }
        ensure!(missing.is_empty(), "Missing: {missing:?}");
        let mut before = Snapshot::new();
        for key in next.files.keys() {
            before.insert(key.clone(), self.capture(key)?);
        }
        if let Some(name) = &next.target.name
            && next.target.originals.is_empty()
        {
            for key in self.load(name, true)?.files.keys() {
                let original = active.originals.get(key).unwrap_or(&before[key]);
                next.target.originals.insert(key.clone(), original.clone());
            }
        }
        let rollback = Change {
            target: active.clone(),
            files: before,
            reload: next.reload,
        };
        write(
            &journal,
            &Pending {
                state,
                rollback: rollback.clone(),
            },
        )?;
        if let Err(error) = self.execute(&next) {
            self.recover().with_context(|| {
                format!("{error:#}. Rollback incomplete. Check files and run rice-manager recover")
            })?;
            return Err(error.context("Switch rolled back"));
        }
        self.finish(&State {
            active: next.target,
            undo: Some(rollback),
        })
    }
}

impl Store {
    pub fn clear_previous(&self) -> Result<()> {
        self.idle()?;
        if self.state()?.undo.is_some() {
            write(&self.root.join("state.json"), &State::default())?;
        }
        Ok(())
    }
}

//! Enumerate actual object references, including all rollback paths. A
//! 64-character hexadecimal profile name is still a name, never a blob.
use crate::{
    reload::{Effects, validate_palette},
    store::{Blob, Profile, Store, read},
    transaction::{Active, Change, Pending, Snapshot, State},
};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeSet;

struct Index<'a> {
    store: &'a Store,
    marked: BTreeSet<String>,
}

impl Index<'_> {
    fn asset(&mut self, hash: &str) -> Result<()> {
        if self.marked.insert(hash.to_owned()) {
            self.store.bytes(hash)?;
        }
        Ok(())
    }

    fn file(&mut self, path: &str, blob: &Blob) -> Result<()> {
        ensure!(blob.mode <= 0o777, "Invalid mode for {path}");
        // Link destinations must be safe relative to each link's location,
        // even if two entries share a previously verified object.
        if self.marked.insert(blob.hash.clone()) || blob.link {
            self.store
                .verify_blob(path, blob)
                .with_context(|| format!("Checking {path}"))?;
        }
        Ok(())
    }

    fn files(&mut self, files: &Snapshot) -> Result<()> {
        for (path, blob) in files {
            if let Some(blob) = blob {
                self.file(path, blob)?;
            }
        }
        Ok(())
    }

    fn effects(&mut self, effects: &Effects) -> Result<()> {
        validate_palette(&effects.palette)?;
        for hash in effects.assets() {
            self.asset(hash)?;
        }
        Ok(())
    }

    fn profile(&mut self, profile: &Profile) -> Result<()> {
        for (path, blob) in &profile.files {
            self.file(path, blob)?;
        }
        if let Some(hash) = &profile.preview {
            self.asset(hash)?;
        }
        self.effects(&profile.effects)
    }

    fn active(&mut self, active: &Active) -> Result<()> {
        self.files(&active.originals)?;
        self.files(&active.source_values)?;
        self.effects(&active.effects)?;
        self.effects(&active.base)?;
        if let Some(layer) = &active.underlay {
            active.validate_overlay()?;
            self.files(&layer.covered)?;
            self.files(&layer.local_edits)?;
            self.active(&layer.profile)?;
        }
        Ok(())
    }

    fn change(&mut self, change: &Change) -> Result<()> {
        self.files(&change.files)?;
        self.files(&change.local_edits)?;
        self.active(&change.target)
    }

    fn state(&mut self, state: &State) -> Result<()> {
        self.active(&state.active)?;
        self.files(&state.expected)?;
        if let Some(undo) = &state.undo {
            self.change(undo).context("Checking undo")?;
        }
        Ok(())
    }

    fn pending(&mut self, pending: Pending) -> Result<()> {
        self.state(&pending.state)?;
        self.change(&pending.rollback)?;
        self.effects(&pending.attempted)
    }
}

#[derive(Deserialize)]
struct Vim {
    vim: Option<String>,
}

impl Store {
    pub fn verified_references(&self) -> Result<BTreeSet<String>> {
        let mut index = Index {
            store: self,
            marked: BTreeSet::new(),
        };
        for name in self.names()? {
            index
                .profile(&self.load(&name, false)?)
                .with_context(|| format!("Checking profile {name}"))?;
        }
        index
            .state(&self.state()?)
            .context("Checking session state")?;
        for id in self.backup_names()? {
            index
                .change(&self.read_backup(&id)?)
                .with_context(|| format!("Checking backup {id}"))?;
        }
        let pending = self.root.join("pending.json");
        if pending.try_exists()? {
            index
                .pending(read(&pending)?)
                .context("Checking interrupted switch")?;
        }
        let vim = self.root.join("vim.json");
        if vim.try_exists()?
            && let Some(hash) = read::<Vim>(&vim)?.vim
        {
            index.asset(&hash).context("Checking Vim override")?;
        }
        let swaybg = self.root.join("swaybg.json");
        if swaybg.try_exists()?
            && let Some(hash) = read::<Option<String>>(&swaybg)?
        {
            index.asset(&hash).context("Checking swaybg image")?;
        }
        Ok(index.marked)
    }

    pub fn check(&self, name: Option<String>, as_json: bool) -> Result<()> {
        let (names, backups, objects) = if let Some(name) = name {
            let mut index = Index {
                store: self,
                marked: BTreeSet::new(),
            };
            index.profile(&self.load(&name, false)?)?;
            (vec![name], vec![], index.marked.len())
        } else {
            (
                self.names()?,
                self.backup_names()?,
                self.verified_references()?.len(),
            )
        };
        if as_json {
            println!(
                "{}",
                json!({"profiles":names,"backups":backups,"objects":objects})
            );
        } else {
            for n in names {
                println!("{n} OK");
            }
        }
        Ok(())
    }
}

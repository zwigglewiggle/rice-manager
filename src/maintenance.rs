//! Atomic single-file replacements with a replayable metadata batch for rename,
//! migration and deletion. The exclusive store lock covers the entire batch.
use crate::{
    store::{Profile, Store, read, write},
    transaction::{Change, Snapshot, State, Switch, references},
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Batch(BTreeMap<String, Option<Value>>);

impl Batch {
    pub fn set(&mut self, key: &str, value: &impl serde::Serialize) -> Result<()> {
        self.0
            .insert(key.to_owned(), Some(serde_json::to_value(value)?));
        Ok(())
    }
    pub fn remove(&mut self, key: &str) {
        self.0.insert(key.to_owned(), None);
    }
}

impl Store {
    fn metadata_path(&self, key: &str) -> Result<PathBuf> {
        if let Some((dir, name)) = key.split_once('/') {
            ensure!(
                matches!(dir, "profiles" | "backups"),
                "Invalid metadata path"
            );
            self.manifest(
                name.strip_suffix(".json")
                    .context("Invalid metadata path")?,
            )?;
        } else {
            ensure!(
                matches!(
                    key,
                    "state.json" | "favorites.json" | "schedule.json" | "migration.json"
                ),
                "Invalid metadata path"
            );
        }
        Ok(self.root.join(key))
    }
    pub fn commit(&self, batch: Batch) -> Result<()> {
        self.idle()?;
        for key in batch.0.keys() {
            self.metadata_path(key)?;
        }
        write(&self.root.join("maintenance.json"), &batch)?;
        self.resume_batch()
    }
    pub fn resume_batch(&self) -> Result<()> {
        let file = self.root.join("maintenance.json");
        let batch: Batch = read(&file)?;
        // Publish replacements before deleting older names. Replays are idempotent.
        for deletion in [false, true] {
            for (key, value) in &batch.0 {
                if deletion != value.is_none() {
                    continue;
                }
                let dst = self.metadata_path(key)?;
                if let Some(v) = value {
                    write(&dst, v)?;
                } else if dst.try_exists()? {
                    fs::remove_file(&dst)?;
                    File::open(dst.parent().unwrap())?.sync_all()?;
                }
            }
        }
        fs::remove_file(file)?;
        File::open(&self.root)?.sync_all()?;
        Ok(())
    }

    fn backup_path(&self, id: &str) -> Result<PathBuf> {
        self.manifest(id)?;
        Ok(self.root.join("backups").join(format!("{id}.json")))
    }
    pub fn backup_names(&self) -> Result<Vec<String>> {
        let path = self.root.join("backups");
        if !path.try_exists()? {
            return Ok(vec![]);
        }
        let mut ids = vec![];
        for item in fs::read_dir(path)? {
            let item = item?;
            if let Some(id) = item
                .file_name()
                .to_str()
                .and_then(|s| s.strip_suffix(".json"))
            {
                self.backup_path(id)?;
                ids.push(id.to_owned());
            }
        }
        ids.sort();
        Ok(ids)
    }
    pub fn read_backup(&self, id: &str) -> Result<Change> {
        read(&self.backup_path(id)?)
    }
    fn new_backup(&self, id: &str, change: &Change) -> Result<()> {
        let path = self.backup_path(id)?;
        ensure!(!path.try_exists()?, "Backup already exists");
        write(&path, change)?;
        println!("Backup: {id}");
        Ok(())
    }
    pub fn rescue(&self, change: &Change) -> Result<()> {
        self.new_backup(&Self::unique("rescue")?, change)
    }
    fn unique(prefix: &str) -> Result<String> {
        Ok(format!(
            "{prefix}-{}",
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        ))
    }
    pub fn backup(&self, id: Option<String>) -> Result<()> {
        self.idle()?;
        let state = self.state()?;
        let name = state.active.name.as_deref().context("No active profile")?;
        let profile = self.load(name, true)?;
        let mut keys: Snapshot = state.active.originals.clone();
        keys.extend(state.expected);
        for key in self.expand(&profile)? {
            keys.insert(key, None);
        }
        let files = self.sample(
            &keys,
            true,
            profile.effects.stack.is_some() || state.active.base.stack.is_some(),
        )?;
        let change = Change {
            reload: state.active.session(),
            target: state.active,
            files,
        };
        self.new_backup(&id.unwrap_or(Self::unique("backup")?), &change)
    }
    pub fn forget_backup(&self, id: &str) -> Result<()> {
        self.read_backup(id)?;
        let mut batch = Batch::default();
        batch.remove(&format!("backups/{id}.json"));
        self.commit(batch)
    }

    pub fn rename_or_delete(&self, name: &str, new: Option<&str>, force: bool) -> Result<()> {
        self.idle()?;
        let profile = self.load(name, true)?;
        let mut batch = Batch::default();
        self.edit_schedule(name, new, &mut batch)?;
        let mut state = self.state()?;
        if let Some(new) = new {
            ensure!(!self.manifest(new)?.try_exists()?, "Name in use");
            batch.set(&format!("profiles/{new}.json"), &profile)?;
        } else if state.active.name.as_deref() == Some(name) {
            ensure!(
                force,
                "Active profile. Reset it first or use --force to back up and reset."
            );
            self.apply(Switch::Reset, false, true, false)?;
            state = self.state()?;
        }
        let update = |target: &mut Option<String>| {
            if target.as_deref() == Some(name) {
                *target = new.map(str::to_owned);
            }
        };
        update(&mut state.active.name);
        if let Some(u) = &mut state.undo {
            update(&mut u.target.name);
        }
        for id in self.backup_names()? {
            let mut backup = self.read_backup(&id)?;
            if backup.target.name.as_deref() == Some(name) {
                update(&mut backup.target.name);
                batch.set(&format!("backups/{id}.json"), &backup)?;
            }
        }
        let mut fav = self.favorites()?;
        if fav.remove(name)
            && let Some(n) = new
        {
            fav.insert(n.to_owned());
        }
        batch.set("favorites.json", &fav)?;
        batch.set("state.json", &state)?;
        batch.remove(&format!("profiles/{name}.json"));
        self.commit(batch)?;
        self.publish_vim(&state.active)
    }

    pub fn gc(&self, prune: bool, json_output: bool) -> Result<()> {
        if prune {
            self.idle()?;
        }
        let mut marked = BTreeSet::new();
        for name in self.names()? {
            let p: Profile = self.load(&name, true)?;
            references(&serde_json::to_value(p)?, &mut marked);
        }
        let state: State = self.state()?;
        references(&serde_json::to_value(state)?, &mut marked);
        for id in self.backup_names()? {
            references(&serde_json::to_value(self.read_backup(&id)?)?, &mut marked);
        }
        for file in ["pending.json", "maintenance.json", "vim.json"] {
            let path = self.root.join(file);
            if path.try_exists()? {
                references(&read(&path)?, &mut marked);
            }
        }
        let mut objects = vec![];
        let mut bytes = 0;
        let dir = self.root.join("objects");
        if dir.try_exists()? {
            for entry in fs::read_dir(&dir)? {
                let entry = entry?;
                let key = entry.file_name().to_string_lossy().to_string();
                if key.len() != 64
                    || !key.bytes().all(|c| c.is_ascii_hexdigit())
                    || marked.contains(&key)
                {
                    continue;
                }
                ensure!(entry.file_type()?.is_file(), "Unexpected object: {key}");
                bytes += entry.metadata()?.len();
                objects.push(key);
            }
        }
        objects.sort();
        if prune {
            for key in &objects {
                fs::remove_file(dir.join(key))?;
            }
            File::open(dir)?.sync_all()?;
        }
        if json_output {
            println!(
                "{}",
                json!({"dry_run":!prune,"objects":objects,"bytes":bytes})
            );
        } else {
            for hash in &objects {
                println!("{hash}");
            }
            println!(
                "{} objects, {bytes} bytes. {}",
                objects.len(),
                if prune {
                    "Removed."
                } else {
                    "Dry run. Use --prune to remove."
                }
            );
        }
        Ok(())
    }
}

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

#[derive(serde::Serialize, serde::Deserialize)]
struct Backup {
    #[serde(flatten)]
    change: Change,
    // Older and user-named snapshots are always retained, regardless of name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rescue_created_ns: Option<u64>,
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
    fn new_backup(&self, id: &str, change: &Change, rescue_created_ns: Option<u64>) -> Result<()> {
        let path = self.backup_path(id)?;
        ensure!(!path.try_exists()?, "Backup already exists");
        write(
            &path,
            &Backup {
                change: change.clone(),
                rescue_created_ns,
            },
        )?;
        println!("Backup: {id}");
        Ok(())
    }
    pub fn rescue(&self, change: &Change) -> Result<()> {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)?
            .as_nanos()
            .try_into()?;
        // A partial overlay rollback is sufficient for undo. A named rescue
        // must also work after the user has left the underlying profile.
        let mut backup = change.clone();
        let mut additional = change.target.originals.clone();
        additional.retain(|key, _| !change.files.contains_key(key));
        if !additional.is_empty() {
            backup
                .files
                .extend(self.sample(&additional, true, change.target.full())?);
        }
        backup.record_edits(&self.state()?.expected);
        self.new_backup(&format!("rescue-{timestamp}"), &backup, Some(timestamp))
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
        keys.extend(state.expected.clone());
        if let Some(base) = state.active.base_name() {
            for key in self.expand(&self.load(base, true)?)? {
                keys.insert(key, None);
            }
        }
        for key in self.expand(&profile)? {
            keys.insert(key, None);
        }
        let files = self.sample(&keys, true, state.active.full())?;
        let mut change = Change {
            reload: state.active.session(),
            target: state.active,
            files,
            local_edits: Snapshot::new(),
        };
        change.record_edits(&state.expected);
        self.new_backup(&id.unwrap_or(Self::unique("backup")?), &change, None)
    }
    pub fn retain_rescues(&self, count: usize, prune: bool, as_json: bool) -> Result<()> {
        let mut rescues = vec![];
        for id in self.backup_names()? {
            let backup: Backup = read(&self.backup_path(&id)?)?;
            if let Some(timestamp) = backup.rescue_created_ns {
                rescues.push((timestamp, id));
            }
        }
        rescues.sort();
        let remove: Vec<_> = rescues
            .iter()
            .take(rescues.len().saturating_sub(count))
            .map(|(_, id)| id)
            .collect();
        if prune && !remove.is_empty() {
            let mut batch = Batch::default();
            for id in &remove {
                batch.remove(&format!("backups/{id}.json"));
            }
            self.commit(batch)?;
        }
        if as_json {
            println!(
                "{}",
                json!({"dry_run": !prune, "remove": remove, "kept": rescues.len() - remove.len()})
            );
        } else {
            for id in &remove {
                println!("{id}");
            }
            println!(
                "{} automatic backups. {}",
                remove.len(),
                if prune {
                    "Removed. Review rice-manager gc to reclaim storage."
                } else {
                    "Dry run. Use --prune to remove."
                }
            );
        }
        Ok(())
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
        } else if state.active.base_name() == Some(name) {
            anyhow::bail!("Clear the overlay before deleting the base profile");
        } else if state.active.name.as_deref() == Some(name) {
            ensure!(
                force,
                "Active profile. Reset it first or use --force to back up and reset."
            );
            let switch = if state.active.underlay.is_some() {
                Switch::ClearOverlay
            } else {
                Switch::Reset
            };
            self.apply(switch, false, true, false)?;
            state = self.state()?;
        }
        state.active.rename_reference(name, new);
        if let Some(u) = &mut state.undo {
            u.target.rename_reference(name, new);
        }
        for id in self.backup_names()? {
            let mut backup: Backup = read(&self.backup_path(&id)?)?;
            if backup.change.target.rename_reference(name, new) {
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
        for file in [
            "pending.json",
            "maintenance.json",
            "vim.json",
            "swaybg.json",
        ] {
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

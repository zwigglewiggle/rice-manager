//! The only reader of the historic profile trees. Never invoke a compositor
//! when importing. Validate and pin every file before publishing the catalog.
use super::{
    home, key,
    legacy::{self, CONF, GEN, LUA},
    session::{self, LIVE, Stack},
    source, verify,
};
use crate::{
    desktop::Desktop,
    maintenance::Batch,
    profiles::machine,
    store::{Blob, Profile, Store, digest, read},
    transaction::{Active, Change, Snapshot, State},
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, os::unix::fs::PermissionsExt, path::Path};

fn sources(stack: &Stack) -> Vec<String> {
    legacy::managed(stack)
        .into_iter()
        .map(|(rel, dir)| {
            if dir {
                format!("{}/", key(&rel))
            } else {
                key(&rel)
            }
        })
        .collect()
}

fn managed(p: &Profile, k: &str) -> bool {
    !machine(k)
        && p.sources
            .iter()
            .any(|s| k == s || s.ends_with('/') && k.starts_with(s))
}

fn asset(data: &[u8], store: &Store) -> Result<Blob> {
    Ok(Blob {
        hash: store.put(data)?,
        mode: 0o600,
        link: false,
    })
}

impl Store {
    pub fn migration_available(&self) -> Result<bool> {
        Ok(!self.root.join("migration.json").exists()
            && (source()?.join("profiles").is_dir() || self.root.join("collection.json").exists()))
    }
    pub fn legacy_pending(&self) -> Result<bool> {
        Ok(!self.root.join("migration.json").exists() && source()?.join("pending").try_exists()?)
    }

    pub(super) fn convert(&self, dir: &Path, name: &str) -> Result<Profile> {
        Ok(self.convert_with_source(dir, name)?.0)
    }

    fn convert_with_source(
        &self,
        dir: &Path,
        name: &str,
    ) -> Result<(Profile, BTreeMap<String, Blob>)> {
        self.manifest(name)?;
        let info = session::info(dir)?;
        ensure!(info.name == name, "Wrong profile name");
        let stack = info.stack;
        let mut p = Profile::new(Desktop::Hyprland, sources(&stack));
        p.effects.stack = Some(stack.clone());
        p.source = read::<Value>(&dir.join("info.json"))?["source"]
            .as_str()
            .map(str::to_owned);
        let mut entries = BTreeMap::new();
        super::inventory(dir, dir, &mut entries)?;
        for (rel, hash) in entries {
            let Some(path) = rel.strip_prefix("home/") else {
                continue;
            };
            let k = key(path);
            if !managed(&p, &k) {
                continue;
            }
            let file = dir.join(&rel);
            let link = file.is_symlink();
            let bytes = if link {
                let target = fs::read_link(&file)?;
                super::validate_link(&k, &target)?;
                ensure!(
                    hash == format!("link {}", target.display()),
                    "Link changed: {k}"
                );
                target.as_os_str().as_encoded_bytes().to_vec()
            } else {
                let bytes = fs::read(&file)?;
                ensure!(digest(&bytes) == hash, "File changed: {k}");
                bytes
            };
            let mode = file.symlink_metadata()?.permissions().mode() & 0o777;
            p.files.insert(
                k,
                Blob {
                    hash: self.put(&bytes)?,
                    mode,
                    link,
                },
            );
        }
        let override_file = source()?.join("vim").join(format!("{name}.vim"));
        for f in [
            override_file,
            dir.join("vim.vim"),
            dir.join("home/.vimrc"),
            dir.join("home/.vim/vimrc"),
            dir.join("home/.config/vim/vimrc"),
        ] {
            if f.is_file() {
                ensure!(!f.is_symlink(), "Linked Vim script");
                p.effects.vim = Some(self.put(&fs::read(f)?)?);
                break;
            }
        }
        // Compare the active files against the historic profile, before replacing
        // wallpaper paths and embedding a copy in the portable snapshot.
        let original = p.files.clone();
        if stack.ii() && !info.wallpaper.is_empty() {
            self.embed_wallpaper(&mut p, &session::wallpaper(dir)?)?;
        }
        self.validate_full(&p)?;
        self.refresh_assets(&mut p)?;
        Ok((p, original))
    }

    fn validate_full(&self, p: &Profile) -> Result<()> {
        let stack = p.effects.stack.as_ref().context("Missing stack")?;
        stack.validate()?;
        let data = |rel: &str| {
            self.bytes(
                &p.files
                    .get(&key(rel))
                    .with_context(|| format!("Missing {rel}"))?
                    .hash,
            )
        };
        let lua = String::from_utf8(data(LUA)?)?;
        if stack.ii() {
            data(session::SHELL)?;
            serde_json::from_slice::<Value>(&data(CONF)?)?;
            serde_json::from_slice::<Value>(&data(&format!("{GEN}/colors.json"))?)?;
        } else {
            ensure!(
                lua.contains("rice start") || lua.contains("rice-manager start"),
                "Missing modular autostart"
            );
            if stack.background != "none" {
                ensure!(self.modular_wall(p).is_some(), "Missing wallpaper");
            }
        }
        Ok(())
    }

    fn embed_wallpaper(&self, p: &mut Profile, wall: &Path) -> Result<()> {
        ensure!(
            wall.is_file() && !wall.is_symlink(),
            "Missing or linked wallpaper"
        );
        let ext = wall
            .extension()
            .and_then(|e| e.to_str())
            .context("Missing wallpaper extension")?;
        ensure!(
            ext.len() <= 10 && ext.bytes().all(|c| c.is_ascii_alphanumeric()),
            "Invalid wallpaper extension"
        );
        let rel = format!("{GEN}/wallpaper/rice-background.{ext}");
        let bytes = fs::read(wall)?;
        let blob = asset(&bytes, self)?;
        p.effects.wallpaper = Some(blob.hash.clone());
        p.files.insert(key(&rel), blob);
        let target = home()?.join(&rel);
        let mut cfg: Value = serde_json::from_slice(
            &self.bytes(
                &p.files
                    .get(&key(CONF))
                    .context("Missing configuration")?
                    .hash,
            )?,
        )?;
        ensure!(
            cfg.is_object() && (cfg["background"].is_null() || cfg["background"].is_object()),
            "Invalid background"
        );
        cfg["background"]["wallpaperPath"] = json!(target);
        p.files
            .insert(key(CONF), asset(&serde_json::to_vec_pretty(&cfg)?, self)?);
        p.files.insert(
            key(&format!("{GEN}/wallpaper/path.txt")),
            asset(format!("{}\n", target.display()).as_bytes(), self)?,
        );
        Ok(())
    }
    fn modular_wall(&self, p: &Profile) -> Option<String> {
        let prefix = key(&format!("{LIVE}/wallpaper."));
        p.files
            .iter()
            .find(|(k, _)| k.starts_with(&prefix))
            .map(|(_, b)| b.hash.clone())
    }
    fn refresh_assets(&self, p: &mut Profile) -> Result<()> {
        if !p.effects.stack.as_ref().unwrap().ii() {
            p.effects.wallpaper = self.modular_wall(p);
        }
        p.effects.palette = self.auto_palette(p)?;
        Ok(())
    }

    pub fn refresh_hypr(&self, p: &mut Profile) -> Result<()> {
        self.validate_full(p)?;
        if p.effects.stack.as_ref().unwrap().ii() {
            let cfg: Value = serde_json::from_slice(&self.bytes(&p.files[&key(CONF)].hash)?)?;
            if let Some(path) = cfg["background"]["wallpaperPath"]
                .as_str()
                .filter(|s| !s.is_empty())
            {
                self.embed_wallpaper(p, Path::new(path))?;
            }
        }
        self.refresh_assets(p)
    }

    pub fn migrate(&self, dry_run: bool, as_json: bool, reviewed: Option<&str>) -> Result<()> {
        self.idle()?;
        ensure!(
            !self.root.join("migration.json").exists(),
            "Already migrated"
        );
        let previous = self.state()?;
        ensure!(
            previous.active.name.is_none() && previous.active.originals.is_empty(),
            "Run rice-manager reset in the active session before migration"
        );
        let base = source()?;
        let mut root = base.clone();
        let mut pins = BTreeMap::<String, String>::new();
        if self.root.join("collection.json").is_file() {
            let index: Value = read(&self.root.join("collection.json"))?;
            pins = serde_json::from_value(index["profiles"].clone())?;
            if !base.join("profiles").is_dir() {
                let generation = index["generation"].as_str().context("Missing generation")?;
                ensure!(
                    generation.starts_with("import-") && !generation.contains('/'),
                    "Invalid generation"
                );
                root = self.root.join(generation);
            }
        }
        let lock = root.join("lock");
        let _lock = if lock.is_file() {
            let f = fs::File::open(lock)?;
            f.try_lock_shared().context("Legacy store is busy")?;
            Some(f)
        } else {
            None
        };
        let tmp = tempfile::tempdir()?;
        let stage = self.staging(&tmp);
        let current_file = root.join("current.json");
        let current_name = current_file
            .is_file()
            .then(|| read::<String>(&current_file))
            .transpose()?;
        let mut current_source = BTreeMap::new();
        let mut dirty = vec![];
        let mut profiles = BTreeMap::new();
        let mut batch = Batch::default();
        let mut undo_backup = None;
        if current_name.is_some()
            && let Some(undo) = previous.undo
        {
            let id = "pre-migration-undo";
            ensure!(
                !self
                    .root
                    .join("backups/pre-migration-undo.json")
                    .try_exists()?,
                "Backup name in use: {id}"
            );
            self.verify_files(&undo.files, undo.target.full())?;
            batch.set("backups/pre-migration-undo.json", &undo)?;
            undo_backup = Some(id);
        }
        for entry in fs::read_dir(root.join("profiles"))? {
            let entry = entry?;
            ensure!(
                entry.file_type()?.is_dir(),
                "Expected a plain profile directory"
            );
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| anyhow::anyhow!("Invalid profile name"))?;
            ensure!(
                !self.manifest(&name)?.try_exists()?,
                "Profile name in use: {name}"
            );
            let hash = verify(&entry.path(), &name)?;
            if let Some(pin) = pins.get(&name) {
                ensure!(*pin == hash, "Snapshot differs from prior import: {name}");
            }
            let (mut profile, original) = stage.convert_with_source(&entry.path(), &name)?;
            if current_name.as_ref() == Some(&name) {
                current_source = original;
            }
            ensure!(
                hash == verify(&entry.path(), &name)?,
                "Source changed during migration"
            );
            let preview = root
                .join("previews")
                .join(format!("{}.png", digest(name.as_bytes())));
            if preview.is_file() && !preview.is_symlink() {
                profile.preview = Some(stage.put(&fs::read(preview)?)?);
            }
            batch.set(&format!("profiles/{name}.json"), &profile)?;
            profiles.insert(name, profile);
        }
        ensure!(!profiles.is_empty(), "No profiles");
        let mut fav = self.favorites()?;
        if root.join("favorites.json").is_file() {
            fav.extend(
                read::<Vec<String>>(&root.join("favorites.json"))?
                    .into_iter()
                    .filter(|n| profiles.contains_key(n)),
            );
        }
        batch.set("favorites.json", &fav)?;
        if root.join("day-night.json").is_file() && !self.root.join("schedule.json").exists() {
            let plan: crate::schedule::Plan = read(&root.join("day-night.json"))?;
            plan.validate()?;
            batch.set("schedule.json", &plan)?;
        }
        if let Some(name) = current_name.clone() {
            let current = profiles.get(&name).context("Unknown current profile")?;
            let mut keys: Snapshot = Snapshot::new();
            for p in profiles.values() {
                for k in self
                    .expand(p)?
                    .into_iter()
                    .chain(p.files.keys().cloned())
                    .chain(super::absent_files(p))
                {
                    keys.insert(k, None);
                }
            }
            for key in keys.keys() {
                self.location(key, false, true)?;
            }
            let originals = stage.sample(&keys, true, true)?;
            let mut expected = originals.clone();
            for (key, value) in &mut expected {
                if managed(current, key) {
                    let stored = current_source.remove(key);
                    if *value != stored {
                        dirty.push(key.clone());
                    }
                    *value = stored;
                }
            }
            let active = Active {
                name: Some(name),
                wm: Desktop::Hyprland,
                session_wm: Desktop::Hyprland,
                originals: originals.clone(),
                effects: current.effects.clone(),
                base: current.effects.clone(),
                underlay: None,
                source_values: Active::normalized_sources(current, &expected),
            };
            let mut backup = Change {
                target: active.clone(),
                files: originals,
                reload: Desktop::Hyprland,
                local_edits: Snapshot::new(),
            };
            ensure!(
                !self.root.join("backups/pre-migration.json").exists(),
                "Backup name in use: pre-migration"
            );
            backup.record_edits(&expected);
            batch.set("backups/pre-migration.json", &backup)?;
            let mut state = State {
                active,
                expected,
                undo: None,
            };
            let dir = root.join("undo");
            if dir.is_dir() {
                let old = session::info(&dir)?.name;
                verify(&dir, &old)?;
                let p = stage.convert(&dir, &old)?;
                let mut files = state.active.originals.clone();
                for (k, b) in p.files {
                    files.insert(k, Some(b));
                }
                let mut target = state.active.clone();
                target.name = profiles.contains_key(&old).then_some(old);
                target.effects = p.effects;
                target.source_values.clear();
                state.undo = Some(Change {
                    target,
                    files,
                    reload: Desktop::Hyprland,
                    local_edits: Snapshot::new(),
                });
            }
            batch.set("state.json", &state)?;
        }
        batch.set(
            "migration.json",
            &json!({"version":2,"profiles":profiles.keys().collect::<Vec<_>>()}),
        )?;
        let data = serde_json::to_value(&batch)?;
        let id = digest(&serde_json::to_vec(&data)?);
        ensure!(
            reviewed.is_none_or(|value| value == id),
            "The migration inputs have changed. Preview the migration again."
        );
        // Do not publish even an orphaned object until every input and the
        // review ID have passed. Skip temporary pre-normalization objects.
        let mut referenced = std::collections::BTreeSet::new();
        crate::transaction::references(&data, &mut referenced);
        for entry in fs::read_dir(stage.root.join("objects"))? {
            let hash = entry?
                .file_name()
                .into_string()
                .map_err(|_| anyhow::anyhow!("Invalid staged object"))?;
            if !referenced.contains(&hash) {
                continue;
            }
            if dry_run {
                if self.root.join("objects").join(&hash).try_exists()? {
                    self.bytes(&hash)?;
                }
            } else {
                self.put(&stage.bytes(&hash)?)?;
            }
        }
        if !dry_run {
            self.commit(batch)?;
            self.publish_vim(&self.state()?.active)?;
        }
        if as_json {
            println!(
                "{}",
                json!({"dry_run":dry_run, "id":id, "current":current_name,
                "profiles":profiles.keys().collect::<Vec<_>>(), "dirty":dirty,
                "pre_migration_backup":current_name.is_some(), "undo_backup":undo_backup})
            );
            return Ok(());
        }
        if dry_run {
            println!(
                "Migration preview. {} profiles. No changes written.",
                profiles.len()
            );
            for name in profiles.keys() {
                println!("  {name}");
            }
            if let Some(name) = &current_name {
                println!("Current profile: {name}. Migration will create a pre-migration backup.");
            }
        } else {
            println!(
                "Migrated {} profiles. The legacy collection is unchanged.",
                profiles.len()
            );
        }
        if let Some(name) = undo_backup {
            println!("Backup for the previous undo step: {name}");
        }
        if !dirty.is_empty() {
            if dry_run {
                println!("Local changes that will block a switch affecting these files:");
            } else {
                println!("Local changes in the active profile (preserved in pre-migration):");
            }
            for key in dirty {
                println!("  {key}");
            }
            println!(
                "After migration, review rice-manager diff and run rice-manager update to keep these edits before switching."
            );
        }
        Ok(())
    }

    pub fn recover_legacy(&self, files_only: bool) -> Result<()> {
        ensure!(
            files_only,
            "Use recover --files-only from a TTY to restore the previous format"
        );
        let dir = source()?.join("pending");
        let name = session::info(&dir)?.name;
        verify(&dir, &name)?;
        let p = self.convert(&dir, &name)?;
        let mut files: Snapshot = p
            .files
            .iter()
            .map(|(k, b)| (k.clone(), Some(b.clone())))
            .collect();
        for k in self.expand(&p)?.into_iter().chain(super::absent_files(&p)) {
            files.entry(k).or_insert(None);
        }
        self.verify_files(&files, true)?;
        self.rescue(&Change {
            target: Active {
                effects: p.effects.clone(),
                ..Active::default()
            },
            files: self.sample(&files, true, true)?,
            reload: Desktop::Hyprland,
            local_edits: Snapshot::new(),
        })?;
        for (k, b) in files {
            self.restore(&k, b.as_ref(), true)?;
        }
        crate::store::write(&source()?.join("current.json"), &name)?;
        let archive = tempfile::tempdir_in(source()?)?.keep();
        fs::rename(dir, archive.join("recovered"))?;
        println!("Legacy files restored. Restart the session and run rice-manager migrate.");
        Ok(())
    }
}

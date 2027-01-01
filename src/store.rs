use crate::{desktop::Desktop, reload::Effects, transaction::State};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    fs::{self, File, Permissions},
    io::Write,
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Blob {
    pub hash: String,
    pub mode: u32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub link: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Profile {
    pub version: u8,
    pub wm: Desktop,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub overlay: bool,
    pub files: BTreeMap<String, Blob>,
    pub preview: Option<String>,
    #[serde(default)]
    pub requires: Vec<String>,
    #[serde(default)]
    pub sources: Vec<String>,
    #[serde(default)]
    pub excludes: Vec<String>,
    #[serde(default)]
    pub effects: Effects,
    #[serde(default)]
    pub source: Option<String>,
}

pub struct Store {
    pub root: PathBuf,
    pub config: PathBuf,
    _lock: Option<File>,
}

pub fn xdg(var: &str, fallback: &str) -> Result<PathBuf> {
    let home = env::var_os("HOME").context("HOME missing")?;
    let path = env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(home).join(fallback));
    ensure!(path.is_absolute(), "Expected absolute path");
    Ok(path)
}

pub fn read<T: DeserializeOwned>(p: &Path) -> Result<T> {
    Ok(serde_json::from_slice(
        &fs::read(p).with_context(|| p.display().to_string())?,
    )?)
}

pub fn atomic(p: &Path, bytes: &[u8], mode: u32) -> Result<()> {
    let parent = p.parent().context("No parent directory")?;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(parent)?;
    let mut tmp = NamedTempFile::new_in(parent)?;
    tmp.write_all(bytes)?;
    tmp.as_file()
        .set_permissions(Permissions::from_mode(mode & 0o777))?;
    tmp.as_file().sync_all()?;
    tmp.persist(p)?;
    File::open(parent)?.sync_all()?;
    Ok(())
}

pub fn write<T: Serialize>(p: &Path, data: &T) -> Result<()> {
    atomic(p, &serde_json::to_vec_pretty(data)?, 0o600)
}

pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

impl Store {
    pub fn open(readonly: bool) -> Result<Self> {
        let root = xdg("XDG_DATA_HOME", ".local/share")?.join("rice-manager");
        let config = xdg("XDG_CONFIG_HOME", ".config")?;
        ensure!(
            !root.is_symlink() && root != config,
            "Invalid store directory"
        );
        for dir in ["profiles", "objects", "backups"] {
            let path = root.join(dir);
            ensure!(!path.is_symlink(), "Linked store directory");
            if !readonly {
                fs::DirBuilder::new()
                    .recursive(true)
                    .mode(0o700)
                    .create(path)?;
            }
        }
        let path = root.join("lock");
        ensure!(!path.is_symlink(), "Invalid lock");
        let lock = if readonly && !path.try_exists()? {
            None
        } else {
            let lock = File::options()
                .read(true)
                .write(!readonly)
                .create(!readonly)
                .open(path)?;
            let start = std::time::Instant::now();
            loop {
                let acquired = if readonly {
                    lock.try_lock_shared()
                } else {
                    lock.try_lock()
                };
                match acquired {
                    Ok(()) => break,
                    Err(std::fs::TryLockError::WouldBlock) if start.elapsed().as_secs() < 3 => {
                        std::thread::sleep(std::time::Duration::from_millis(40))
                    }
                    Err(err) => return Err(err).context("Another rice-manager is running"),
                }
            }
            Some(lock)
        };
        let store = Self {
            root,
            config,
            _lock: lock,
        };
        if store.root.join("maintenance.json").try_exists()? {
            ensure!(
                !readonly,
                "Interrupted metadata operation. Run rice-manager recover"
            );
            store.resume_batch()?;
        }
        Ok(store)
    }

    // Temporary object store for migration. It shares the live target paths
    // but has no access to the destination's metadata or lock file.
    pub fn staging(&self, dir: &tempfile::TempDir) -> Store {
        Store {
            root: dir.path().to_owned(),
            config: self.config.clone(),
            _lock: None,
        }
    }

    pub fn manifest(&self, name: &str) -> Result<PathBuf> {
        ensure!(
            !name.is_empty()
                && name.len() <= 96
                && name.trim() == name
                && name
                    .chars()
                    .all(|c| c.is_alphanumeric() || " _-.".contains(c))
                && !name.starts_with(['.', '-']),
            "Invalid profile name"
        );
        Ok(self.root.join("profiles").join(format!("{name}.json")))
    }

    pub fn target(&self, key: &str) -> Result<PathBuf> {
        ensure!(!key.starts_with("@home/"), "Reserved path: {key}");
        self.location(key, false, false)
    }

    // Only the trusted Hyprland adapter can select non-XDG configuration files.
    pub fn location(&self, key: &str, directory: bool, allow_link: bool) -> Result<PathBuf> {
        let (mut path, rel) = if let Some(rel) = key.strip_prefix("@home/") {
            ensure!(crate::hypr::allowed(rel), "Invalid component path: {key}");
            (crate::hypr::home()?, rel)
        } else {
            (self.config.clone(), key)
        };
        ensure!(
            !path.is_symlink(),
            "Symlinked configuration root. Select a regular directory as XDG_CONFIG_HOME."
        );
        let mut parts = rel.split('/').peekable();
        while let Some(part) = parts.next() {
            ensure!(
                !matches!(part, "" | "." | "..") && !part.contains(char::is_control),
                "Invalid path: {key}"
            );
            path.push(part);
            let last = parts.peek().is_none();
            ensure!(!path.starts_with(&self.root), "Target inside store: {key}");
            if path.is_symlink() {
                ensure!(
                    last && allow_link && !directory && crate::hypr::icon(key),
                    "Symlink in {key}. Select regular files in an unlinked directory, or exclude the linked path with --exclude."
                );
            } else if path.try_exists()? {
                ensure!(
                    if !last || directory {
                        path.is_dir()
                    } else {
                        path.is_file()
                    },
                    "Invalid target: {key}"
                );
            }
        }
        Ok(path)
    }

    pub fn put(&self, data: &[u8]) -> Result<String> {
        let hash = digest(data);
        let path = self.root.join("objects").join(&hash);
        if path.try_exists()? {
            self.bytes(&hash)?;
        } else {
            atomic(&path, data, 0o600)?;
        }
        Ok(hash)
    }

    pub fn bytes(&self, hash: &str) -> Result<Vec<u8>> {
        ensure!(
            hash.len() == 64 && hash.bytes().all(|c| c.is_ascii_hexdigit()),
            "Invalid digest"
        );
        let path = self.root.join("objects").join(hash);
        ensure!(path.symlink_metadata()?.is_file(), "Invalid object: {hash}");
        let data = fs::read(path)?;
        ensure!(digest(&data) == hash, "Damaged object: {hash}");
        Ok(data)
    }

    pub fn examine(&self, key: &str, persist: bool, links: bool) -> Result<Option<Blob>> {
        let path = self.location(key, false, links)?;
        let link = path.is_symlink();
        if !link && !path.try_exists()? {
            return Ok(None);
        }
        let mode = path.symlink_metadata()?.permissions().mode() & 0o777;
        let data = if link {
            let dst = fs::read_link(path)?;
            crate::hypr::validate_link(key, &dst)?;
            dst.as_os_str().as_encoded_bytes().to_vec()
        } else {
            fs::read(path)?
        };
        let hash = if persist {
            self.put(&data)?
        } else {
            digest(&data)
        };
        Ok(Some(Blob { hash, mode, link }))
    }

    pub fn restore(&self, key: &str, blob: Option<&Blob>, links: bool) -> Result<()> {
        let path = self.location(key, false, links)?;
        if let Some(b) = blob {
            let bytes = self.bytes(&b.hash)?;
            if b.link {
                let dest = Path::new(std::str::from_utf8(&bytes)?);
                crate::hypr::validate_link(key, dest)?;
                let parent = path.parent().unwrap();
                fs::DirBuilder::new()
                    .recursive(true)
                    .mode(0o700)
                    .create(parent)?;
                let tmp = tempfile::tempdir_in(parent)?;
                let file = tmp.path().join("link");
                std::os::unix::fs::symlink(dest, &file)?;
                fs::rename(file, &path)?;
                File::open(parent)?.sync_all()?;
            } else {
                atomic(&path, &bytes, b.mode)?;
            }
        } else if path.is_symlink() || path.try_exists()? {
            fs::remove_file(&path)?;
            File::open(path.parent().unwrap())?.sync_all()?;
        }
        Ok(())
    }

    pub fn load(&self, name: &str, verify: bool) -> Result<Profile> {
        let mut p: Profile = read(&self.manifest(name)?)?;
        ensure!(
            matches!(p.version, 1 | 2) && !p.files.is_empty(),
            "Unsupported or empty profile"
        );
        if p.sources.is_empty() {
            p.sources = p.files.keys().cloned().collect();
        }
        crate::bundle::validate_requirements(&p.requires)?;
        let full = p.effects.stack.is_some();
        if let Some(stack) = &p.effects.stack {
            ensure!(p.wm == Desktop::Hyprland && !p.overlay, "Invalid stack");
            stack.validate()?;
        }
        for (key, b) in &p.files {
            if full {
                self.location(key, false, true)?;
            } else {
                self.target(key)?;
            }
            ensure!(
                b.mode <= 0o777 && (!b.link || full && crate::hypr::icon(key)),
                "Invalid mode or link: {key}"
            );
            if verify {
                self.verify_blob(key, b)?;
            }
        }
        if verify {
            for hash in p.assets() {
                self.bytes(hash)?;
            }
        }
        Ok(p)
    }

    pub fn verify_blob(&self, key: &str, b: &Blob) -> Result<()> {
        ensure!(b.mode <= 0o777, "Invalid mode: {key}");
        let data = self.bytes(&b.hash)?;
        if b.link {
            crate::hypr::validate_link(key, Path::new(std::str::from_utf8(&data)?))?;
        }
        Ok(())
    }

    pub fn names(&self) -> Result<Vec<String>> {
        let mut names = vec![];
        if !self.root.join("profiles").try_exists()? {
            return Ok(names);
        }
        for f in fs::read_dir(self.root.join("profiles"))? {
            let file = f?.file_name();
            if let Some(n) = file.to_str().and_then(|s| s.strip_suffix(".json")) {
                names.push(n.to_owned());
            }
        }
        names.sort();
        Ok(names)
    }

    pub fn favorites(&self) -> Result<BTreeSet<String>> {
        let path = self.root.join("favorites.json");
        if path.try_exists()? {
            read(&path)
        } else {
            Ok(BTreeSet::new())
        }
    }

    pub fn favorite(&self, name: String) -> Result<()> {
        self.load(&name, false)?;
        let mut fav = self.favorites()?;
        if !fav.remove(&name) {
            fav.insert(name);
        }
        write(&self.root.join("favorites.json"), &fav)
    }

    pub fn catalog(&self) -> Result<Value> {
        let state: State = self.state()?;
        let fav = self.favorites()?;
        let mut items = vec![];
        for name in self.names()? {
            match self.load(&name, false) {
                Ok(p) => items.push(self.describe(&name, &p, fav.contains(&name))?),
                Err(e) => items.push(json!({"name":name,"missing":[e.to_string()],"palette":[]})),
            }
        }
        Ok(
            json!({"current":state.active.name, "overlay":state.active.underlay.is_some(), "base_profile":state.active.base_name(), "undo":state.undo.is_some(),"items":items,
                "schedule":self.schedule_report(&state, None),
                "pending":self.root.join("pending.json").exists(), "backups": self.backup_names()?,
                "migration_available":self.migration_available()?,"config":self.config}),
        )
    }
}

impl Profile {
    pub fn assets(&self) -> impl Iterator<Item = &String> {
        self.preview.iter().chain(self.effects.assets())
    }
    pub fn missing(&self) -> Vec<String> {
        let mut missing = self.wm.missing();
        if let Some(stack) = &self.effects.stack {
            missing.extend(stack.missing().unwrap_or_else(|e| vec![e.to_string()]));
        }
        for program in &self.requires {
            if !crate::desktop::installed(program) && !missing.contains(program) {
                missing.push(program.clone());
            }
        }
        missing
    }
}

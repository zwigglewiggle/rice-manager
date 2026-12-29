use crate::{desktop::Desktop, transaction::State};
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
}

#[derive(Serialize, Deserialize)]
pub struct Profile {
    pub version: u8,
    pub wm: Desktop,
    pub files: BTreeMap<String, Blob>,
    pub preview: Option<String>,
    #[serde(default)]
    pub requires: Vec<String>,
}

pub struct Store {
    pub root: PathBuf,
    config: PathBuf,
    _lock: File,
}

fn xdg(var: &str, fallback: &str) -> Result<PathBuf> {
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
    pub fn open() -> Result<Self> {
        let root = xdg("XDG_DATA_HOME", ".local/share")?.join("rice-manager");
        let config = xdg("XDG_CONFIG_HOME", ".config")?;
        for dir in ["profiles", "objects"] {
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(root.join(dir))?;
        }
        let lock = File::options()
            .create(true)
            .append(true)
            .open(root.join("lock"))?;
        lock.try_lock().context("Another rice-manager is running")?;
        Ok(Self {
            root,
            config,
            _lock: lock,
        })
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
        let mut path = self.config.clone();
        ensure!(!path.is_symlink(), "Symlinked configuration root");
        for part in key.split('/') {
            ensure!(
                !matches!(part, "" | "." | "..") && !part.contains(char::is_control),
                "Invalid path: {key}"
            );
            path.push(part);
            ensure!(!path.is_symlink(), "Symlinks not supported: {key}");
        }
        ensure!(
            !path.starts_with(&self.root) && (!path.try_exists()? || path.is_file()),
            "Invalid target: {key}"
        );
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
        let data = fs::read(self.root.join("objects").join(hash))?;
        ensure!(digest(&data) == hash, "Damaged object: {hash}");
        Ok(data)
    }

    pub fn capture(&self, key: &str) -> Result<Option<Blob>> {
        let path = self.target(key)?;
        if !path.try_exists()? {
            return Ok(None);
        }
        let mode = path.metadata()?.permissions().mode() & 0o777;
        Ok(Some(Blob {
            hash: self.put(&fs::read(path)?)?,
            mode,
        }))
    }

    pub fn restore(&self, key: &str, blob: Option<&Blob>) -> Result<()> {
        let path = self.target(key)?;
        if let Some(b) = blob {
            atomic(&path, &self.bytes(&b.hash)?, b.mode)?;
        } else if path.try_exists()? {
            fs::remove_file(&path)?;
            File::open(path.parent().unwrap())?.sync_all()?;
        }
        Ok(())
    }

    pub fn save(
        &self,
        name: String,
        wm: Desktop,
        keys: Vec<String>,
        preview: Option<PathBuf>,
        requires: Vec<String>,
    ) -> Result<()> {
        crate::bundle::validate_requirements(&requires)?;
        let path = self.manifest(&name)?;
        ensure!(!path.try_exists()?, "Profile already exists");
        let mut files = BTreeMap::new();
        for key in keys {
            let item = self
                .capture(&key)?
                .with_context(|| format!("Missing file: {key}"))?;
            files.insert(key, item);
        }
        let preview = preview.map(|p| self.put(&fs::read(p)?)).transpose()?;
        write(
            &path,
            &Profile {
                version: 1,
                wm,
                files,
                preview,
                requires,
            },
        )
    }

    pub fn load(&self, name: &str, verify: bool) -> Result<Profile> {
        let p: Profile = read(&self.manifest(name)?)?;
        ensure!(
            p.version == 1 && !p.files.is_empty(),
            "Unsupported or empty profile"
        );
        for (key, b) in &p.files {
            self.target(key)?;
            if verify {
                self.bytes(&b.hash)?;
            }
        }
        if let Some(hash) = &p.preview {
            self.bytes(hash)?;
        }
        Ok(p)
    }

    pub fn names(&self) -> Result<Vec<String>> {
        let mut names = vec![];
        for f in fs::read_dir(self.root.join("profiles"))? {
            let file = f?.file_name();
            if let Some(n) = file.to_str().and_then(|s| s.strip_suffix(".json")) {
                names.push(n.to_owned());
            }
        }
        names.sort();
        Ok(names)
    }

    fn favorites(&self) -> Result<BTreeSet<String>> {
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
                Ok(p) => items.push(
                    json!({"name":name,"fav":fav.contains(&name),"detail":format!("{:?}",p.wm),
                    "photo":p.preview.as_ref().map(|h|self.root.join("objects").join(h)),
                    "palette":["#232738","#efeade","#9ae4c6","#f9bb80","#96c8ff","#e88080"],
                    "missing":p.missing(),"pos":"oben","gap":10,"radius":8,"border":2}),
                ),
                Err(e) => items.push(json!({"name":name,"missing":[e.to_string()],"palette":[]})),
            }
        }
        Ok(json!({"current":state.active.name,"undo":state.undo.is_some(),"items":items}))
    }
}

impl Profile {
    pub fn missing(&self) -> Vec<String> {
        let mut missing = self.wm.missing();
        for program in &self.requires {
            if !crate::desktop::installed(program) && !missing.contains(program) {
                missing.push(program.clone());
            }
        }
        missing
    }
}

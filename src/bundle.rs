//! Portable bundles contain configuration files and metadata, never hooks.
use crate::{
    collection::Collection,
    desktop::Desktop,
    store::{Blob, Profile, Store, atomic, digest, write},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

const MAX_FILE: u64 = 32 * 1024 * 1024;
const MAX_TOTAL: u64 = 256 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: u32,
    name: String,
    wm: Desktop,
    #[serde(default)]
    requires: Vec<String>,
    preview_sha256: Option<String>,
    files: Vec<Entry>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    path: String,
    sha256: String,
    #[serde(default)]
    executable: bool,
}

pub fn validate_requirements(items: &[String]) -> Result<()> {
    ensure!(items.len() <= 128, "Too many dependencies");
    for name in items {
        ensure!(
            !name.is_empty()
                && name.len() <= 128
                && name.as_bytes()[0].is_ascii_alphanumeric()
                && name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._+-".contains(&c)),
            "Expected an executable name: {name}"
        );
    }
    Ok(())
}

fn key_valid(key: &str) -> Result<()> {
    ensure!(
        !key.contains('\\')
            && key.len() <= 1024
            && key
                .split('/')
                .all(|c| !matches!(c, "" | "." | "..") && !c.contains(char::is_control)),
        "Invalid portable path: {key}"
    );
    ensure!(
        !matches!(
            key,
            "hypr/monitors.conf"
                | "hypr/workspaces.conf"
                | "hypr/hypridle.conf"
                | "hypr/monitors.lua"
                | "hypr/workspaces.lua"
                | "monitors.xml"
                | "kwinoutputconfig.json"
        ),
        "Machine-specific file excluded: {key}"
    );
    Ok(())
}

fn limited(path: &Path, max: u64) -> Result<Vec<u8>> {
    let meta = path
        .symlink_metadata()
        .with_context(|| path.display().to_string())?;
    ensure!(
        meta.is_file() && meta.len() <= max,
        "Expected bounded regular file: {}",
        path.display()
    );
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(max + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= max, "Size limit exceeded");
    Ok(bytes)
}

fn under(dir: &Path, key: &str) -> Result<PathBuf> {
    key_valid(key)?;
    ensure!(
        dir.symlink_metadata()?.is_dir(),
        "Expected a plain directory"
    );
    let mut path = dir.to_owned();
    for part in key.split('/') {
        path.push(part);
        ensure!(!path.is_symlink(), "Refusing symlink: {key}");
    }
    Ok(path)
}

struct Bundle {
    manifest: Manifest,
    files: BTreeMap<String, Vec<u8>>,
    preview: Option<Vec<u8>>,
}

impl Bundle {
    fn validate(&self) -> Result<()> {
        let m = &self.manifest;
        ensure!(m.version == 1, "Unknown rice.toml version");
        ensure!(
            (1..=4096).contains(&m.files.len()) && m.files.len() == self.files.len(),
            "Missing, duplicate or excessive files"
        );
        validate_requirements(&m.requires)?;
        let mut total = 0;
        for entry in &m.files {
            key_valid(&entry.path)?;
            let data = self.files.get(&entry.path).context("Missing file")?;
            ensure!(
                digest(data) == entry.sha256,
                "Checksum mismatch: {}",
                entry.path
            );
            total += data.len() as u64;
            ensure!(
                data.len() as u64 <= MAX_FILE && total <= MAX_TOTAL,
                "Size limit exceeded"
            );
        }
        ensure!(
            self.preview.as_deref().map(digest) == m.preview_sha256,
            "Preview checksum mismatch"
        );
        if let Some(data) = &self.preview {
            ensure!(data.len() as u64 <= MAX_FILE, "Preview too large");
        }
        Ok(())
    }

    fn load(store: &Store, dir: &Path) -> Result<Self> {
        ensure!(
            dir.symlink_metadata()?.is_dir(),
            "Expected bundle directory"
        );
        let text = String::from_utf8(limited(&dir.join("rice.toml"), 1024 * 1024)?)?;
        let manifest: Manifest = Manifest::decode(&text).context("Invalid rice.toml")?;
        store.manifest(&manifest.name)?;
        ensure!(
            manifest.version == 1 && manifest.files.len() <= 4096,
            "Unsupported manifest"
        );
        let mut files = BTreeMap::new();
        let mut remaining = MAX_TOTAL;
        for entry in &manifest.files {
            let path = under(&dir.join("config"), &entry.path)?;
            let bytes = limited(&path, MAX_FILE.min(remaining))?;
            remaining -= bytes.len() as u64;
            ensure!(
                files.insert(entry.path.clone(), bytes).is_none(),
                "Duplicate file"
            );
        }
        let preview = manifest
            .preview_sha256
            .as_ref()
            .map(|_| limited(&dir.join("preview"), MAX_FILE))
            .transpose()?;
        let bundle = Self {
            manifest,
            files,
            preview,
        };
        bundle.validate()?;
        Ok(bundle)
    }

    fn describe(&self) {
        let m = &self.manifest;
        println!("{} · {:?} · {} files", m.name, m.wm, m.files.len());
        println!("Requirements: {}", m.requires.join(", "));
        for file in &m.files {
            println!(
                "{}{}",
                file.path,
                if file.executable { " (executable)" } else { "" }
            );
        }
    }
}

pub fn inspect(store: &Store, dir: &Path) -> Result<()> {
    Bundle::load(store, dir)?.describe();
    Ok(())
}

pub fn import(
    store: &Store,
    collection: Option<&Collection>,
    dir: &Path,
    name: Option<String>,
) -> Result<()> {
    let bundle = Bundle::load(store, dir)?;
    let m = bundle.manifest;
    let name = name.unwrap_or(m.name);
    let dst = store.manifest(&name)?;
    ensure!(
        !dst.try_exists()? && !collection.is_some_and(|c| c.contains(&name)),
        "Name in use. Choose --name"
    );
    let mut files = BTreeMap::new();
    for entry in m.files {
        store.target(&entry.path)?;
        let hash = store.put(&bundle.files[&entry.path])?;
        files.insert(
            entry.path,
            Blob {
                hash,
                mode: if entry.executable { 0o700 } else { 0o600 },
            },
        );
    }
    let preview = bundle.preview.as_ref().map(|p| store.put(p)).transpose()?;
    let profile = Profile {
        version: 1,
        wm: m.wm,
        files,
        preview,
        requires: m.requires,
    };
    write(&dst, &profile)?;
    println!(
        "Imported {name}. Review files before use. Missing: {:?}",
        profile.missing()
    );
    Ok(())
}

pub fn export(
    store: &Store,
    collection: Option<&Collection>,
    name: &str,
    dst: &Path,
    keys: Vec<String>,
) -> Result<()> {
    ensure!(
        !dst.try_exists()? && !dst.is_symlink(),
        "Choose a new directory"
    );
    let mut files = BTreeMap::new();
    let mut entries = vec![];
    let mut remaining = MAX_TOTAL;
    let mut add = |path: String, bytes: Vec<u8>, executable: bool| -> Result<()> {
        key_valid(&path)?;
        ensure!(
            bytes.len() as u64 <= MAX_FILE.min(remaining),
            "Size limit exceeded"
        );
        remaining -= bytes.len() as u64;
        entries.push(Entry {
            sha256: digest(&bytes),
            path: path.clone(),
            executable,
        });
        ensure!(files.insert(path, bytes).is_none(), "Duplicate file");
        Ok(())
    };
    let (wm, requires, preview) = if let Some(c) = collection.filter(|c| c.contains(name)) {
        ensure!(
            !keys.is_empty(),
            "Choose individual config files with --file for full profiles"
        );
        let config = c.intact(store, name)?.join("home/.config");
        for key in keys {
            let path = under(&config, &key)?;
            let bytes = limited(&path, MAX_FILE)?;
            add(
                key,
                bytes,
                path.metadata()?.permissions().mode() & 0o100 != 0,
            )?;
        }
        (Desktop::Hyprland, vec![], None)
    } else {
        let profile = store.load(name, true)?;
        let selected = if keys.is_empty() {
            profile.files.keys().cloned().collect()
        } else {
            keys
        };
        for key in selected {
            let blob = profile.files.get(&key).context("Unknown profile file")?;
            add(key, store.bytes(&blob.hash)?, blob.mode & 0o100 != 0)?;
        }
        (
            profile.wm,
            profile.requires,
            profile.preview.map(|h| store.bytes(&h)).transpose()?,
        )
    };
    let manifest = Manifest {
        version: 1,
        name: name.into(),
        wm,
        requires,
        preview_sha256: preview.as_deref().map(digest),
        files: entries,
    };
    let bundle = Bundle {
        manifest,
        files,
        preview,
    };
    bundle.validate()?;
    let parent = dst
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let stage = tempfile::tempdir_in(parent)?;
    let data = bundle.manifest.encode()?;
    ensure!(data.len() <= 1024 * 1024, "Manifest too large");
    atomic(&stage.path().join("rice.toml"), data.as_bytes(), 0o600)?;
    for (key, bytes) in &bundle.files {
        atomic(&stage.path().join("config").join(key), bytes, 0o600)?;
    }
    if let Some(bytes) = &bundle.preview {
        atomic(&stage.path().join("preview"), bytes, 0o600)?;
    }
    fs::rename(stage.path(), dst)?;
    bundle.describe();
    println!("Check for private paths, credentials and redistribution rights before sharing.");
    Ok(())
}

// Version 1 accepts a strict line-oriented TOML subset. Double-quoted strings
// and one-line arrays use the common TOML/JSON representation.
impl Manifest {
    fn encode(&self) -> Result<String> {
        use std::fmt::Write;
        let mut out = format!(
            "version = 1\nname = {}\nwm = {}\nrequires = {}\n",
            serde_json::to_string(&self.name)?,
            serde_json::to_string(&self.wm)?,
            serde_json::to_string(&self.requires)?
        );
        if let Some(hash) = &self.preview_sha256 {
            writeln!(out, "preview_sha256 = \"{hash}\"")?;
        }
        for item in &self.files {
            writeln!(
                out,
                "\n[[files]]\npath = {}\nsha256 = \"{}\"\nexecutable = {}",
                serde_json::to_string(&item.path)?,
                item.sha256,
                item.executable
            )?;
        }
        Ok(out)
    }

    fn decode(text: &str) -> Result<Self> {
        use serde_json::{Map, Value};
        let mut root = Map::new();
        let mut files: Vec<Value> = Vec::new();
        for (index, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if line == "[[files]]" {
                ensure!(files.len() < 4096, "Too many files");
                files.push(Value::Object(Map::new()));
                continue;
            }
            let (key, value) = line.split_once('=').context("Expected key = value")?;
            let key = key.trim();
            let value = value.trim();
            ensure!(
                matches!(
                    key,
                    "version"
                        | "wm"
                        | "name"
                        | "requires"
                        | "preview_sha256"
                        | "path"
                        | "sha256"
                        | "executable"
                ),
                "Unknown field: {key}"
            );
            let data: Value = serde_json::from_str(value)
                .with_context(|| format!("Invalid value on line {}", index + 1))?;
            ensure!(
                match key {
                    "version" => data.is_u64(),
                    "executable" => data.is_boolean(),
                    "requires" => data.is_array(),
                    _ => data.is_string(),
                },
                "Invalid field type: {key}"
            );
            let table = match files.last_mut() {
                Some(Value::Object(t)) => t,
                _ => &mut root,
            };
            ensure!(
                table.insert(key.to_owned(), data).is_none(),
                "Duplicate key: {key}"
            );
        }
        root.insert("files".into(), Value::Array(files));
        Ok(serde_json::from_value(Value::Object(root))?)
    }
}

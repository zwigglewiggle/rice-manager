//! Optional compatibility with the earlier local Hyprland manager.
//! Imports are private, immutable generations. Only an explicit import trusts
//! the installed session helper. Profile contents must also be trusted.
use crate::store::{Store, digest, read, write};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Serialize, Deserialize)]
pub struct Collection {
    helper_hash: String,
    generation: String,
    profiles: BTreeMap<String, String>,
}

fn home() -> Result<PathBuf> {
    let p = PathBuf::from(env::var_os("HOME").context("HOME missing")?);
    ensure!(p.is_absolute(), "Expected absolute HOME");
    Ok(p)
}
fn source() -> Result<PathBuf> {
    Ok(home()?.join(".local/share/rice"))
}
fn helper() -> Result<PathBuf> {
    Ok(home()?.join(".local/bin/rice"))
}

fn hash(path: &Path) -> Result<String> {
    Ok(digest(
        &fs::read(path).with_context(|| path.display().to_string())?,
    ))
}

fn inventory(root: &Path, dir: &Path, result: &mut BTreeMap<String, String>) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;
        let key = path
            .strip_prefix(root)?
            .to_str()
            .context("Non-UTF8 path")?
            .to_owned();
        if kind.is_dir() {
            inventory(root, &path, result)?;
            continue;
        }
        if key == "hashes.json" {
            ensure!(kind.is_file(), "Invalid hash manifest");
            continue;
        }
        let value = if kind.is_symlink() {
            let dest = fs::read_link(&path)?;
            ensure!(
                dest.is_relative() && path.canonicalize()?.starts_with(root.canonicalize()?),
                "External link: {key}"
            );
            format!("link {}", dest.display())
        } else {
            ensure!(kind.is_file(), "Unsupported file: {key}");
            hash(&path)?
        };
        result.insert(key, value);
    }
    Ok(())
}

fn verify(path: &Path, name: &str) -> Result<String> {
    ensure!(
        path.is_dir() && !path.is_symlink(),
        "Invalid profile directory"
    );
    let mut actual = BTreeMap::new();
    inventory(path, path, &mut actual)?;
    let manifest = path.join("hashes.json");
    let expected: BTreeMap<String, String> = read(&manifest)?;
    ensure!(actual == expected, "Profile contents changed: {name}");
    let info: Value = read(&path.join("info.json"))?;
    ensure!(info["name"] == name, "Wrong profile name");
    hash(&manifest)
}

fn copy(src: &Path, dst: &Path) -> Result<()> {
    ensure!(!src.is_symlink(), "Invalid source");
    ensure!(
        Command::new("cp")
            .args(["-a", "--reflink=auto", "--"])
            .arg(src)
            .arg(dst)
            .status()?
            .success(),
        "Could not copy {}",
        src.display()
    );
    Ok(())
}

impl Collection {
    pub fn open(store: &Store) -> Result<Option<Self>> {
        let file = store.root.join("collection.json");
        if !file.try_exists()? {
            return Ok(None);
        }
        let c: Self = read(&file)?;
        ensure!(
            c.generation.starts_with("import-") && !c.generation.contains('/'),
            "Invalid generation"
        );
        for name in c.profiles.keys() {
            store.manifest(name)?;
        }
        Ok(Some(c))
    }

    fn program(&self) -> Result<Command> {
        let exe = helper()?;
        ensure!(
            hash(&exe)? == self.helper_hash,
            "Session helper changed. Review it and run import-rice again"
        );
        Ok(Command::new(exe))
    }

    pub fn run(&self, args: &[&str]) -> Result<()> {
        ensure!(
            self.program()?.args(args).status()?.success(),
            "Rice session command failed"
        );
        Ok(())
    }

    fn rows(&self) -> Result<Value> {
        let output = self.program()?.arg("catalog").output()?;
        ensure!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(serde_json::from_slice(&output.stdout)?)
    }

    pub fn import(store: &Store) -> Result<()> {
        store.idle()?;
        let base = source()?;
        let helper_hash = hash(&helper()?)?;
        let mut c = Self {
            helper_hash,
            generation: String::new(),
            profiles: BTreeMap::new(),
        };
        c.run(&["check"])?;
        let rows = c.rows()?;
        let lock = fs::File::options()
            .append(true)
            .create(true)
            .open(base.join("lock"))?;
        lock.try_lock().context("Rice is busy")?;
        ensure!(
            !base.join("pending").try_exists()?,
            "Recover the interrupted Rice switch first"
        );
        let stage = tempfile::Builder::new()
            .prefix("import-")
            .tempdir_in(&store.root)?;
        let dir = stage.path();
        fs::create_dir(dir.join("profiles"))?;
        for row in rows["items"].as_array().context("Invalid catalog")? {
            let name = row["name"].as_str().context("Missing name")?;
            ensure!(
                !store.manifest(name)?.try_exists()?,
                "Native profile already exists: {name}"
            );
            let path = dir.join("profiles").join(name);
            let original = base.join("profiles").join(name);
            copy(&original, &path)?;
            let checksum = verify(&path, name)?;
            ensure!(
                checksum == hash(&original.join("hashes.json"))?,
                "Source changed"
            );
            c.profiles.insert(name.to_owned(), checksum);
        }
        ensure!(!c.profiles.is_empty(), "No profiles");
        for key in [
            "vim",
            "previews",
            "current.json",
            "favorites.json",
            "day-night.json",
        ] {
            let src = base.join(key);
            if src.try_exists()? {
                copy(&src, &dir.join(key))?;
            }
        }
        write(&dir.join("catalog.json"), &rows)?;
        c.generation = dir.file_name().unwrap().to_string_lossy().into_owned();
        let saved = stage.keep();
        write(&store.root.join("collection.json"), &c)?;
        println!(
            "{} profiles verified: {}",
            c.profiles.len(),
            saved.display()
        );
        Ok(())
    }

    pub fn contains(&self, name: &str) -> bool {
        self.profiles.contains_key(name)
    }

    pub fn activate(&self, store: &Store, name: &str) -> Result<()> {
        store.idle()?;
        self.check(store, name)?;
        let snapshot = store
            .root
            .join(&self.generation)
            .join("profiles")
            .join(name);
        let status = Command::new("/usr/bin/python3")
            .args(["-I", "-c", include_str!("session.py")])
            .arg(self.program()?.get_program())
            .arg(snapshot)
            .status()?;
        ensure!(status.success(), "Could not activate imported profile");
        store.clear_previous()
    }

    pub fn check(&self, store: &Store, name: &str) -> Result<()> {
        let pinned = self.profiles.get(name).context("Not imported")?;
        let rel = Path::new("profiles").join(name);
        let path = store.root.join(&self.generation).join(&rel);
        ensure!(&verify(&path, name)? == pinned, "Snapshot changed");
        ensure!(
            &hash(&source()?.join(rel).join("hashes.json"))? == pinned,
            "Source changed. Review and repeat import-rice"
        );
        self.run(&["check", name])
    }

    pub fn catalog(&self, store: &Store, mut native: Value) -> Result<Value> {
        let root = store.root.join(&self.generation);
        let mut saved: Value = read(&root.join("catalog.json"))?;
        let live = self.rows();
        let base = source()?;
        let active = store.state()?.active.name.is_some();
        let mut merged = vec![];
        for item in saved["items"].as_array_mut().context("Invalid catalog")? {
            let name = item["name"].as_str().context("Missing name")?.to_string();
            let pinned = self.profiles.get(&name).context("Unknown profile")?;
            let src = base.join("profiles").join(&name);
            let row = live
                .as_ref()
                .ok()
                .and_then(|v| v["items"].as_array())
                .and_then(|items| items.iter().find(|r| r["name"] == name));
            if let Some(row) = row {
                for key in ["fav", "photo", "missing"] {
                    item[key] = row[key].clone();
                }
            }
            if row.is_none() || hash(&src.join("hashes.json")).as_ref().ok() != Some(pinned) {
                item["missing"] = Value::from(vec!["rice-manager import-rice"]);
            } else if active {
                item["missing"] = Value::from(vec!["rice-manager reset"]);
            }
            if let Some(wall) = item["wall"]
                .as_str()
                .and_then(|s| Path::new(s).strip_prefix(&base).ok())
            {
                item["wall"] = Value::from(root.join(wall).to_string_lossy().into_owned());
            }
            item["imported"] = true.into();
            merged.push(item.take());
        }
        if !active && let Ok(v) = live {
            native["current"] = v["current"].clone();
            native["undo"] = Value::Bool(native["undo"] == true || v["undo"] == true);
        }
        merged.append(native["items"].as_array_mut().context("Invalid catalog")?);
        native["items"] = Value::Array(merged);
        Ok(native)
    }
}

impl Store {
    pub fn idle(&self) -> Result<()> {
        ensure!(
            !self.root.join("pending.json").try_exists()?,
            "Run rice-manager recover first"
        );
        ensure!(
            self.state()?.active.name.is_none(),
            "Run rice-manager reset before switching collections"
        );
        Ok(())
    }
}

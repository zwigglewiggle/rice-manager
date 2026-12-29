mod create;
mod session;
mod switch;
pub mod tools;
use crate::store::{Store, digest, read, write};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use serde_json::json;
use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Serialize, Deserialize)]
pub struct Collection {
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

    fn path(&self, store: &Store, name: &str) -> PathBuf {
        store
            .root
            .join(&self.generation)
            .join("profiles")
            .join(name)
    }
    pub fn contains(&self, name: &str) -> bool {
        self.profiles.contains_key(name)
    }

    pub fn import(store: &Store) -> Result<()> {
        store.idle()?;
        let base = source()?;
        ensure!(
            !base.join("pending").try_exists()?,
            "Recover the interrupted session first"
        );
        let stage = tempfile::Builder::new()
            .prefix("import-")
            .tempdir_in(&store.root)?;
        let dir = stage.path();
        fs::create_dir(dir.join("profiles"))?;
        let mut profiles = BTreeMap::new();
        for entry in fs::read_dir(base.join("profiles"))? {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                continue;
            }
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| anyhow::anyhow!("Invalid profile name"))?;
            ensure!(
                !store.manifest(&name)?.try_exists()?,
                "Profile name in use: {name}"
            );
            let dest = dir.join("profiles").join(&name);
            copy(&entry.path(), &dest)?;
            let checksum = verify(&dest, &name)?;
            switch::validate(&dest)?;
            profiles.insert(name, checksum);
        }
        ensure!(!profiles.is_empty(), "No profiles");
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
        let c = Self {
            generation: dir.file_name().unwrap().to_string_lossy().into_owned(),
            profiles,
        };
        let saved = stage.keep();
        write(&store.root.join("collection.json"), &c)?;
        println!(
            "{} profiles verified: {}",
            c.profiles.len(),
            saved.display()
        );
        Ok(())
    }

    pub fn intact(&self, store: &Store, name: &str) -> Result<PathBuf> {
        let pinned = self.profiles.get(name).context("Not imported")?;
        let dir = self.path(store, name);
        ensure!(&verify(&dir, name)? == pinned, "Snapshot changed");
        ensure!(
            &hash(&source()?.join("profiles").join(name).join("hashes.json"))? == pinned,
            "Source changed. Review and repeat import-rice"
        );
        Ok(dir)
    }

    pub fn check(&self, store: &Store, name: &str) -> Result<()> {
        switch::validate(&self.intact(store, name)?)?
            .stack
            .require()?;
        println!("{name} OK");
        Ok(())
    }

    pub fn activate(&self, store: &Store, name: &str) -> Result<()> {
        store.idle()?;
        switch::switch(&self.intact(store, name)?)?;
        store.clear_previous()
    }

    pub fn catalog(&self, store: &Store, mut native: Value) -> Result<Value> {
        let base = source()?;
        let active = store.state()?.active.name.is_some();
        let fav = favorites()?;
        let mut items = Vec::new();
        for (name, pinned) in &self.profiles {
            let path = self.path(store, name);
            let mut item = entry(&path, name).unwrap_or_else(
                |e| json!({"name":name,"detail":"Invalid","missing":[e.to_string()],"palette":[]}),
            );
            if hash(&base.join("profiles").join(name).join("hashes.json"))
                .as_ref()
                .ok()
                != Some(pinned)
            {
                item["missing"] = json!(["rice-manager import-rice"]);
            } else if active {
                item["missing"] = json!(["rice-manager reset"]);
            }
            item["imported"] = true.into();
            item["config_dir"] = json!(path.join("home/.config"));
            item["fav"] = fav.contains(name).into();
            let shot = shot(name)?;
            if shot.is_file() {
                item["photo"] = json!(shot);
            }
            items.push(item);
        }
        // Keep the source collection's order when upgrading an existing import.
        let saved = store.root.join(&self.generation).join("catalog.json");
        if saved.is_file() {
            let old: Value = read(&saved)?;
            if let Some(rows) = old["items"].as_array() {
                items.sort_by_key(|r| {
                    rows.iter()
                        .position(|v| v["name"] == r["name"])
                        .unwrap_or(usize::MAX)
                });
            }
        }
        if !active {
            native["current"] = json!(session::current()?);
            native["undo"] = Value::Bool(native["undo"] == true || base.join("undo").is_dir());
        }
        items.append(native["items"].as_array_mut().context("Invalid catalog")?);
        native["items"] = Value::Array(items);
        Ok(native)
    }
}

fn entry(path: &Path, name: &str) -> Result<Value> {
    let root = path.join("home");
    let stack = session::info(path)?.stack;
    let config: Value = if stack.ii() {
        read(&root.join(switch::CONF))?
    } else {
        json!({})
    };
    let colors: Value = read(&root.join(switch::GEN).join("colors.json")).unwrap_or_default();
    let palette: Vec<_> = [
        "surface",
        "on_surface",
        "primary",
        "secondary",
        "tertiary",
        "error",
    ]
    .iter()
    .zip([
        "#252933", "#dddddd", "#aaccff", "#cdbbff", "#99eecc", "#ee8877",
    ])
    .map(|(key, default)| colors[*key].as_str().unwrap_or(default))
    .collect();
    let lua = fs::read_to_string(root.join(switch::LUA))?;
    let number = |key: &str| {
        lua.lines()
            .rev()
            .filter(|l| l.contains("hl.config("))
            .find_map(|line| {
                let (_, rest) = line.split_once(key)?;
                rest.trim_start()
                    .strip_prefix('=')?
                    .trim_start()
                    .split(|c: char| !c.is_ascii_digit())
                    .next()?
                    .parse::<u32>()
                    .ok()
            })
            .unwrap_or(0)
    };
    let bar = &config["bar"];
    let waffle = config["panelFamily"] == "waffle";
    let pos = if !stack.ii() && stack.bar == "none" {
        "ohne"
    } else if bar["vertical"] == true {
        "links"
    } else if bar["bottom"] == true || waffle {
        "unten"
    } else {
        "oben"
    };
    let detail = if waffle {
        "Quickshell · Waffle".to_owned()
    } else if stack.ii() {
        "Quickshell ii".to_owned()
    } else {
        [
            &stack.bar,
            &stack.launcher,
            &stack.background,
            &stack.notifications,
        ]
        .into_iter()
        .map(String::as_str)
        .filter(|s| *s != "none")
        .collect::<Vec<_>>()
        .join(" · ")
    };
    let wall = if stack.ii() {
        session::wallpaper(path)
    } else {
        session::wallpaper(&root.join(session::LIVE))
    };
    let meta: Value = read(&path.join("info.json"))?;
    Ok(
        json!({"name":name,"detail":detail,"missing":stack.missing()?,"wall":wall.ok(),"source":meta["source"],"palette":palette,"pos":pos,"floating":bar["cornerStyle"]==1,"waffle":waffle,"dock":config["dock"]["enable"]==true,"gap":number("gaps_out"),"radius":number("rounding"),"border":number("border_size")}),
    )
}

fn shot(name: &str) -> Result<PathBuf> {
    Ok(source()?
        .join("previews")
        .join(format!("{}.png", digest(name.as_bytes()))))
}
fn favorites() -> Result<Vec<String>> {
    let file = source()?.join("favorites.json");
    if file.try_exists()? {
        read(&file)
    } else {
        Ok(vec![])
    }
}

pub fn lock() -> Result<fs::File> {
    let base = source()?;
    ensure!(
        base.join("profiles").is_dir(),
        "No Hyprland profile store found"
    );
    let lock = fs::File::options()
        .append(true)
        .create(true)
        .open(base.join("lock"))?;
    lock.try_lock().context("Rice is busy")?;
    Ok(lock)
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

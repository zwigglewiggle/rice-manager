//! Trusted Hyprland session adapter. All changes go through Store::apply.
pub mod create;
mod helpers;
mod legacy;
mod migration;
pub mod session;
use crate::{
    reload::Effects,
    store::{Profile, Store, digest, read},
    transaction::Change,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

pub fn home() -> Result<PathBuf> {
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

pub fn allowed(rel: &str) -> bool {
    [
        legacy::GEN,
        session::LIVE,
        ".local/share/konsole",
        ".local/share/color-schemes",
    ]
    .iter()
    .any(|d| rel == *d || rel.strip_prefix(d).is_some_and(|s| s.starts_with('/')))
}
pub fn icon(key: &str) -> bool {
    key.starts_with("quickshell/ii/assets/icons/")
}

pub fn validate_link(key: &str, dest: &Path) -> Result<()> {
    use std::path::Component;
    ensure!(
        icon(key) && dest.is_relative() && dest.to_str().is_some(),
        "Invalid icon link"
    );
    let mut resolved = Path::new(key).parent().unwrap().to_path_buf();
    for part in dest.components() {
        match part {
            Component::Normal(n) => resolved.push(n),
            Component::ParentDir => {
                resolved.pop();
            }
            Component::CurDir => continue,
            _ => anyhow::bail!("External icon link"),
        }
        ensure!(
            resolved.starts_with("quickshell/ii/assets/icons"),
            "External icon link"
        );
    }
    ensure!(resolved != Path::new(key), "Self-referencing icon");
    Ok(())
}

pub fn key(path: &str) -> String {
    path.strip_prefix(".config/")
        .map(str::to_owned)
        .unwrap_or_else(|| format!("@home/{path}"))
}

pub fn absent_files(p: &Profile) -> Vec<String> {
    p.sources
        .iter()
        .filter(|s| !s.ends_with('/') && !p.files.contains_key(*s))
        .cloned()
        .collect()
}

fn validate_lua(store: &Store, change: &Change) -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let cfg = tmp.path().join(".config");
    for (key, b) in &change.files {
        if key.starts_with("hypr/")
            && let Some(b) = b
        {
            crate::store::atomic(&cfg.join(key), &store.bytes(&b.hash)?, b.mode)?;
        }
    }
    ensure!(
        tmp.path().join(legacy::LUA).is_file(),
        "Missing Hyprland Lua entry"
    );
    crate::process::output(
        Command::new("Hyprland")
            .args(["--verify-config", "-c"])
            .arg(tmp.path().join(legacy::LUA))
            .env("HOME", tmp.path())
            .env("XDG_CONFIG_HOME", &cfg)
            .env("XDG_RUNTIME_DIR", tmp.path())
            .env("XDG_CACHE_HOME", tmp.path().join(".cache")),
        std::time::Duration::from_secs(35),
    )?;
    Ok(())
}
pub fn preflight(store: &Store, change: &Change, old: &Effects) -> Result<()> {
    if let Some(new) = &change.target.effects.stack {
        session::preflight(old.stack.as_ref().unwrap_or(new), new)?;
        validate_lua(store, change)?;
    } else if old.stack.is_some() {
        crate::desktop::unlocked()?;
    }
    Ok(())
}
pub fn stop(old: &Effects, new: &Effects) -> Result<()> {
    if let Some(old) = &old.stack {
        crate::desktop::unlocked()?;
        session::stop(old, new.stack.as_ref().unwrap_or(old))?;
    }
    Ok(())
}

impl Store {
    pub fn stack(&self) -> Result<session::Stack> {
        self.state()?
            .active
            .effects
            .stack
            .context("No full Hyprland session. Migrate or activate a full profile.")
    }
    pub fn describe_hypr(&self, p: &Profile, row: &mut Value) -> Result<()> {
        let stack = p.effects.stack.as_ref().unwrap();
        let data = |rel: &str| -> Result<Vec<u8>> {
            self.bytes(&p.files.get(&key(rel)).context("Incomplete session")?.hash)
        };
        let config: Value = if stack.ii() {
            serde_json::from_slice(&data(legacy::CONF)?)?
        } else {
            json!({})
        };
        let lua = String::from_utf8(data(legacy::LUA)?)?;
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
        row["pos"] = json!(if !stack.ii() && stack.bar == "none" {
            "none"
        } else if bar["vertical"] == true {
            "left"
        } else if bar["bottom"] == true || waffle {
            "bottom"
        } else {
            "top"
        });
        row["waffle"] = json!(waffle);
        row["dock"] = json!(config["dock"]["enable"] == true);
        row["floating"] = json!(bar["cornerStyle"] == 1);
        row["gap"] = json!(number("gaps_out"));
        row["radius"] = json!(number("rounding"));
        row["border"] = json!(number("border_size"));
        row["detail"] = json!(if waffle {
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
        });
        Ok(())
    }
}

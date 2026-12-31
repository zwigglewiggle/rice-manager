//! Portable bundles contain configuration files and metadata, never hooks.
use crate::{
    desktop::Desktop,
    store::{Blob, Profile, Store, atomic, digest, write},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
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
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    overlay: bool,
    #[serde(default)]
    requires: Vec<String>,
    preview_sha256: Option<String>,
    wallpaper_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    palette: Vec<String>,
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
        !crate::profiles::machine(key),
        "Machine-specific file excluded: {key}"
    );
    for blocked in [
        "@home",
        "systemd",
        "autostart",
        "autostart-scripts",
        "environment.d",
        "user-tmpfiles.d",
        "plasma-workspace/env",
        "plasma-workspace/shutdown",
        "fish/conf.d",
        "xdg/autostart",
        "systemd/user-generators",
        "systemd/user-environment-generators",
    ] {
        ensure!(
            key != blocked && !key.starts_with(&format!("{blocked}/")),
            "Blocked startup or reserved path: {key}"
        );
    }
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
    wallpaper: Option<Vec<u8>>,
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
        ensure!(
            self.wallpaper.as_deref().map(digest) == m.wallpaper_sha256,
            "Wallpaper checksum mismatch"
        );
        ensure!(
            self.wallpaper
                .as_ref()
                .is_none_or(|d| d.len() as u64 <= MAX_FILE),
            "Wallpaper too large"
        );
        crate::reload::validate_palette(&m.palette)?;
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
        let manifest: Manifest = toml::from_str(&text).context("Invalid rice.toml")?;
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
        let wallpaper = manifest
            .wallpaper_sha256
            .as_ref()
            .map(|_| limited(&dir.join("wallpaper"), MAX_FILE))
            .transpose()?;
        let bundle = Self {
            wallpaper,
            manifest,
            files,
            preview,
        };
        bundle.validate()?;
        Ok(bundle)
    }

    fn report(&self, contents: bool) -> serde_json::Value {
        let m = &self.manifest;
        let mut budget: usize = 1024 * 1024;
        let mut files = vec![];
        for file in &m.files {
            let bytes = &self.files[&file.path];
            let mut warnings = vec![];
            let lower = file.path.to_lowercase();
            if file.executable {
                warnings.push("executable");
            }
            if [
                ".py", ".lua", ".sh", ".bash", ".zsh", ".fish", ".vim", ".js", ".qml", ".desktop",
            ]
            .iter()
            .any(|ext| lower.ends_with(ext))
            {
                warnings.push("script or application code");
            }
            if [
                ".env",
                "token",
                "secret",
                "credentials",
                "passwd",
                "id_rsa",
                "id_ed25519",
                "password",
                "private_key",
            ]
            .iter()
            .any(|s| lower.contains(s))
            {
                warnings.push("possible private file");
            }
            let text = std::str::from_utf8(bytes)
                .ok()
                .filter(|s| !s.contains('\0'));
            if let Some(s) = text {
                if s.contains("/home/") {
                    warnings.push("personal home path");
                }
                if s.lines().any(|l| {
                    let l = l.to_ascii_lowercase();
                    let word = l.trim().split([' ', '\t', '=']).next().unwrap_or_default();
                    matches!(
                        word,
                        "pager"
                            | "editor"
                            | "sshcommand"
                            | "command"
                            | "shell"
                            | "startup_session"
                            | "watcher"
                    ) || l.split_whitespace().any(|w| w == "launch")
                        || l.split_once('=').is_some_and(|(_, v)| {
                            v.trim_start().trim_start_matches('"').starts_with('!')
                        })
                        || [
                            "exec",
                            "spawn-at-startup",
                            "spawn(",
                            "os.system",
                            "subprocess",
                            "run-shell",
                            "sh -c",
                            "shell-command",
                            "spawn ",
                            "includeif",
                            "hookspath",
                            "fsmonitor",
                            "\"on-",
                            "run-command",
                        ]
                        .iter()
                        .any(|s| l.contains(s))
                }) {
                    warnings.push("execution directive");
                }
            }
            // An empty heuristic scan can never certify a file. Only label
            // the small set of configuration families with known directives.
            if text.is_none()
                || !matches!(
                    lower.split('/').next(),
                    Some("kitty" | "waybar" | "rofi" | "hypr" | "sway" | "i3" | "niri")
                )
            {
                warnings.push("file type or path not assessed");
            }
            let shown = if contents {
                text.map(|s| {
                    let mut n = s.len().min(64 * 1024).min(budget);
                    while !s.is_char_boundary(n) {
                        n -= 1;
                    }
                    budget -= n;
                    &s[..n]
                })
            } else {
                None
            };
            files.push(
                serde_json::json!({"path":file.path,"size":bytes.len(),"sha256":file.sha256,
                "executable":file.executable,"warnings":warnings,"content":shown,
                "truncated":shown.is_some_and(|s|s.len()!=bytes.len())}),
            );
        }
        serde_json::json!({"name":m.name,"wm":m.wm,"overlay":m.overlay,"requires":m.requires,"files":files,
            "palette":m.palette,"preview":self.preview.is_some(),"wallpaper":self.wallpaper.is_some(),
            "id":digest(toml::to_string(m).expect("serializable manifest").as_bytes())})
    }
    fn describe(&self) {
        let m = &self.manifest;
        println!("{} · {:?} · {} files", m.name, m.wm, m.files.len());
        if m.overlay {
            println!("Overlay. Only the listed files and any previous overlay will change.");
        }
        println!("Requirements: {}", m.requires.join(", "));
        for file in self.report(false)["files"].as_array().unwrap() {
            println!("{}", file["path"].as_str().unwrap());
            for w in file["warnings"].as_array().unwrap() {
                println!("  Warning: {}", w.as_str().unwrap());
            }
        }
        println!(
            "Review every file, including those without warnings. Desktop configurations can run programs. Checksums do not establish trust."
        );
    }
}

pub fn inspect(store: &Store, dir: &Path, json: bool) -> Result<()> {
    let bundle = Bundle::load(store, dir)?;
    if json {
        println!("{}", bundle.report(true));
    } else {
        bundle.describe();
    }
    Ok(())
}

pub fn import(
    store: &Store,
    dir: &Path,
    name: Option<String>,
    reviewed: Option<String>,
) -> Result<()> {
    let bundle = Bundle::load(store, dir)?;
    if let Some(id) = reviewed {
        ensure!(
            bundle.report(false)["id"] == id,
            "Bundle changed since inspection"
        );
    }
    let m = bundle.manifest;
    let name = name.unwrap_or(m.name);
    let dst = store.manifest(&name)?;
    ensure!(!dst.try_exists()?, "Name in use. Choose --name");
    let mut profile = Profile::new(m.wm, vec![]);
    profile.requires = m.requires;
    profile.overlay = m.overlay;
    for entry in m.files {
        store.target(&entry.path)?;
        let hash = store.put(&bundle.files[&entry.path])?;
        profile.sources.push(entry.path.clone());
        profile.files.insert(
            entry.path,
            Blob {
                hash,
                mode: if entry.executable { 0o700 } else { 0o600 },
                link: false,
            },
        );
    }
    profile.preview = bundle.preview.as_ref().map(|p| store.put(p)).transpose()?;
    profile.effects.wallpaper = bundle
        .wallpaper
        .as_ref()
        .map(|p| store.put(p))
        .transpose()?;
    profile.effects.palette = m.palette;
    write(&dst, &profile)?;
    println!(
        "Imported {name}. Review files before use. Missing: {:?}",
        profile.missing()
    );
    Ok(())
}

pub fn export(
    store: &Store,
    name: &str,
    dst: &Path,
    keys: Vec<String>,
    dry_run: bool,
    as_json: bool,
    reviewed: Option<&str>,
) -> Result<()> {
    ensure!(
        dry_run || !dst.try_exists()? && !dst.is_symlink(),
        "Choose a new directory"
    );
    let profile = store.load(name, true)?;
    let full = profile.effects.stack.is_some();
    ensure!(
        !full || !keys.is_empty(),
        "Choose individual config files with --file for full profiles"
    );
    let selected = if keys.is_empty() {
        profile.files.keys().cloned().collect()
    } else {
        keys
    };
    let mut files = BTreeMap::new();
    let mut entries = vec![];
    let mut remaining = MAX_TOTAL;
    for key in selected {
        key_valid(&key)?;
        let b = profile.files.get(&key).context("Unknown profile file")?;
        ensure!(!b.link, "Links are local only");
        let bytes = store.bytes(&b.hash)?;
        ensure!(
            bytes.len() as u64 <= MAX_FILE.min(remaining),
            "Size limit exceeded"
        );
        remaining -= bytes.len() as u64;
        entries.push(Entry {
            sha256: b.hash.clone(),
            path: key.clone(),
            executable: b.mode & 0o100 != 0,
        });
        ensure!(files.insert(key, bytes).is_none(), "Duplicate file");
    }
    let preview_sha256 = if full { None } else { profile.preview };
    let wallpaper_sha256 = if full {
        None
    } else {
        profile.effects.wallpaper
    };
    let preview = preview_sha256
        .as_ref()
        .map(|h| store.bytes(h))
        .transpose()?;
    let wallpaper = wallpaper_sha256
        .as_ref()
        .map(|h| store.bytes(h))
        .transpose()?;
    let manifest = Manifest {
        version: 1,
        name: name.into(),
        wm: profile.wm,
        overlay: profile.overlay,
        requires: profile.requires,
        preview_sha256,
        wallpaper_sha256,
        palette: profile.effects.palette,
        files: entries,
    };
    let bundle = Bundle {
        manifest,
        files,
        preview,
        wallpaper,
    };
    bundle.validate()?;
    let data = toml::to_string(&bundle.manifest)?;
    ensure!(
        reviewed.is_none_or(|id| id == digest(data.as_bytes())),
        "Profile changed since review"
    );
    ensure!(data.len() <= 1024 * 1024, "Manifest too large");
    if as_json {
        println!("{}", bundle.report(false));
    } else {
        bundle.describe();
        println!(
            "Check for private paths, credentials, screenshots and redistribution rights before sharing."
        );
    }
    if dry_run {
        return Ok(());
    }
    let parent = dst
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let stage = tempfile::tempdir_in(parent)?;
    atomic(&stage.path().join("rice.toml"), data.as_bytes(), 0o600)?;
    for (key, bytes) in &bundle.files {
        atomic(&stage.path().join("config").join(key), bytes, 0o600)?;
    }
    for (key, data) in [
        ("preview", &bundle.preview),
        ("wallpaper", &bundle.wallpaper),
    ] {
        if let Some(bytes) = data {
            atomic(&stage.path().join(key), bytes, 0o600)?;
        }
    }
    fs::rename(stage.path(), dst)?;
    let _ = stage.keep();
    Ok(())
}

pub fn community(store: &Store) -> Result<serde_json::Value> {
    let exe = std::env::current_exe()?;
    let mut roots = vec![
        exe.parent()
            .unwrap()
            .join("../share/rice-manager/community"),
        store.root.join("community"),
    ];
    if cfg!(debug_assertions) {
        roots.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("community"));
    }
    let mut items = BTreeMap::new();
    for dir in roots {
        if !dir.is_dir() || dir.is_symlink() {
            continue;
        }
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                continue;
            }
            let path = entry.path();
            match Bundle::load(store, &path) {
                Ok(bundle) => {
                    let mut row = bundle.report(false);
                    row["folder"] = serde_json::json!(path);
                    if bundle.preview.is_some() {
                        row["photo"] = serde_json::json!(path.join("preview"));
                    }
                    if bundle.wallpaper.is_some() {
                        row["wall"] = serde_json::json!(path.join("wallpaper"));
                    }
                    items.entry(bundle.manifest.name).or_insert(row);
                }
                Err(e) => eprintln!("Ignoring {}: {e:#}", path.display()),
            }
        }
    }
    Ok(serde_json::json!(items.into_values().collect::<Vec<_>>()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blocked_paths() {
        for key in [
            "autostart/a.desktop",
            "systemd/user/a.service",
            "autostart-scripts/a",
            "fish/conf.d/a",
            "environment.d/x",
            "plasma-workspace/env/x",
            "plasma-workspace/shutdown/x",
            "../x",
            "a//b",
            "@home/.local/share/a",
        ] {
            assert!(key_valid(key).is_err(), "{key}");
        }
        assert!(key_valid("waybar/config.jsonc").is_ok());
    }
}

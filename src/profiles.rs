use crate::{
    desktop::Desktop,
    maintenance::Batch,
    reload::Effects,
    store::{Blob, Profile, Store, write},
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

pub fn machine(key: &str) -> bool {
    matches!(
        key,
        "hypr/monitors.conf"
            | "hypr/monitors.lua"
            | "hypr/workspaces.lua"
            | "hypr/workspaces.conf"
            | "hypr/hypridle.conf"
            | "monitors.xml"
            | "kwinoutputconfig.json"
    )
}

pub fn status(from: &Option<Blob>, to: &Option<Blob>) -> &'static str {
    match (from, to) {
        (None, Some(_)) => "add",
        (Some(_), None) => "delete",
        (Some(a), Some(b)) if a.hash != b.hash || a.link != b.link => "modified",
        (Some(a), Some(b)) if a.mode != b.mode => "mode changed",
        _ => "unchanged",
    }
}

fn excluded(p: &Profile, key: &str) -> bool {
    (p.version >= 2 && machine(key))
        || p.excludes
            .iter()
            .any(|e| key == e || key.strip_prefix(e).is_some_and(|s| s.starts_with('/')))
}

fn text_change(old: &[u8], new: &[u8]) -> Option<String> {
    if old.len() + new.len() > 256 * 1024 || old.contains(&0) || new.contains(&0) {
        return None;
    }
    let a: Vec<_> = std::str::from_utf8(old)
        .ok()?
        .split_inclusive('\n')
        .collect();
    let b: Vec<_> = std::str::from_utf8(new)
        .ok()?
        .split_inclusive('\n')
        .collect();
    let prefix = a.iter().zip(&b).take_while(|(l, r)| l == r).count();
    let tail = a[prefix..]
        .iter()
        .rev()
        .zip(b[prefix..].iter().rev())
        .take_while(|(l, r)| l == r)
        .count();
    let mut out = format!(
        "@@ -{},{} +{},{} @@\n",
        prefix + 1,
        a.len() - tail - prefix,
        prefix + 1,
        b.len() - tail - prefix
    );
    for (lines, mark) in [(&a, '-'), (&b, '+')] {
        for line in &lines[prefix..lines.len() - tail] {
            out.push(mark);
            for c in line.chars() {
                match c {
                    '\n' | '\t' => out.push(c),
                    '\r' => out.push_str("\\r"),
                    c if c.is_control() => out.push_str(&format!("\\x{:02x}", c as u32)),
                    '\u{061c}'
                    | '\u{200e}'
                    | '\u{200f}'
                    | '\u{202a}'..='\u{202e}'
                    | '\u{2066}'..='\u{2069}' => {
                        out.extend(c.escape_unicode());
                    }
                    _ => out.push(c),
                }
            }
            if !line.ends_with('\n') {
                out.push_str("\n\\ No newline at end of file\n");
            }
        }
    }
    Some(out)
}

impl Store {
    pub fn cycle_target(&self, forward: bool) -> Result<String> {
        let active = self.state()?.active;
        let current = if active.underlay.is_some() {
            active.base_name()
        } else {
            active.name.as_deref()
        };
        let session = match active.session() {
            Desktop::Generic => Desktop::detect(),
            wm => wm,
        };
        let mut names = self.names()?;
        if !forward {
            names.reverse();
        }
        if let Some(index) = names.iter().position(|name| Some(name.as_str()) == current) {
            names.rotate_left(index + 1);
        }
        for name in names {
            let profile = self.load(&name, false)?;
            if !profile.overlay && (profile.wm == Desktop::Generic || profile.wm == session) {
                return Ok(name);
            }
        }
        anyhow::bail!(
            "No compatible base profile for this session. Choose an overlay with rice-manager use NAME."
        )
    }

    fn walk(&self, p: &Profile, dir: &str, keys: &mut BTreeSet<String>) -> Result<()> {
        if excluded(p, dir) {
            return Ok(());
        }
        let path = self.location(dir, true, false)?;
        if !path.try_exists()? {
            return Ok(());
        }
        for item in fs::read_dir(path)? {
            let item = item?;
            let key = format!(
                "{dir}/{}",
                item.file_name().to_str().context("Non-UTF8 filename")?
            );
            if excluded(p, &key) {
                continue;
            }
            if item.file_type()?.is_dir() {
                self.walk(p, &key, keys)?;
            } else {
                self.location(&key, false, p.effects.stack.is_some())?;
                keys.insert(key);
            }
        }
        Ok(())
    }

    pub fn expand(&self, p: &Profile) -> Result<BTreeSet<String>> {
        let mut keys = BTreeSet::new();
        for entry in &p.sources {
            let key = entry.strip_suffix('/').unwrap_or(entry);
            ensure!(
                !key.starts_with("@home/") || p.effects.stack.is_some(),
                "Invalid source: {key}"
            );
            if entry.ends_with('/') {
                self.walk(p, key, &mut keys)?;
            } else if !excluded(p, key) {
                let path = self.location(key, false, p.effects.stack.is_some())?;
                if path.try_exists()? || path.is_symlink() {
                    keys.insert(key.to_owned());
                }
            }
        }
        Ok(keys)
    }

    pub fn collect_files(&self, p: &Profile) -> Result<BTreeMap<String, Blob>> {
        let mut files = BTreeMap::new();
        for k in self.expand(p)? {
            files.insert(
                k.clone(),
                self.examine(&k, true, p.effects.stack.is_some())?
                    .context("File disappeared")?,
            );
        }
        ensure!(!files.is_empty(), "No regular files selected");
        Ok(files)
    }

    pub fn save(&self, name: &str, mut p: Profile) -> Result<()> {
        let path = self.manifest(name)?;
        ensure!(!path.try_exists()?, "Profile already exists");
        crate::bundle::validate_requirements(&p.requires)?;
        for exclude in &mut p.excludes {
            *exclude = exclude.trim_end_matches('/').to_owned();
            ensure!(
                exclude
                    .split('/')
                    .all(|c| !matches!(c, "" | "." | "..") && !c.contains(char::is_control)),
                "Invalid exclusion"
            );
        }
        for item in &mut p.sources {
            let key = item.trim_end_matches('/');
            if p.effects.stack.is_none() {
                ensure!(!key.starts_with("@home/"), "Reserved source");
                let dir = self.config.join(key).is_dir();
                ensure!(dir || !item.ends_with('/'), "Expected directory: {item}");
                self.location(key, dir, false)?;
                ensure!(self.config.join(key).try_exists()?, "Missing source: {key}");
                if dir {
                    *item = format!("{key}/");
                }
            }
        }
        p.sources.sort();
        p.sources.dedup();
        p.files = self.collect_files(&p)?;
        if p.effects.palette.is_empty() {
            p.effects.palette = self.auto_palette(&p)?;
        }
        write(&path, &p)
    }

    pub fn update(&self, name: &str) -> Result<()> {
        self.idle()?;
        let mut p = self.load(name, true)?;
        let mut state = self.state()?;
        let active = state.active.name.as_deref() == Some(name);
        ensure!(
            state.active.base_name() != Some(name),
            "Clear the overlay before updating the base profile"
        );
        ensure!(
            p.effects.stack.is_none() || active,
            "Update a full profile only while it is active"
        );
        let files = self.collect_files(&p)?;
        if active {
            // New files already existed before the manager adopted them.
            for (key, b) in &files {
                state
                    .active
                    .originals
                    .entry(key.clone())
                    .or_insert_with(|| Some(b.clone()));
                if let Some(layer) = &mut state.active.underlay {
                    layer.covered.entry(key.clone()).or_insert_with(|| {
                        if layer.profile.originals.contains_key(key) {
                            state
                                .expected
                                .get(key)
                                .cloned()
                                .unwrap_or_else(|| Some(b.clone()))
                        } else {
                            Some(b.clone())
                        }
                    });
                }
                state.expected.insert(key.clone(), Some(b.clone()));
            }
            for key in p.files.keys().filter(|k| !files.contains_key(*k)) {
                state.expected.insert(key.clone(), None);
            }
        }
        p.files = files;
        if p.effects.stack.is_some() {
            self.refresh_hypr(&mut p)?;
            state.active.source_values =
                crate::transaction::Active::normalized_sources(&p, &state.expected);
        }
        if active {
            state.active.effects = if let Some(layer) = &state.active.underlay {
                p.effects.over(&layer.profile.effects)
            } else {
                p.effects.clone()
            };
        }
        let mut batch = Batch::default();
        batch.set(&format!("profiles/{name}.json"), &p)?;
        batch.set("state.json", &state)?;
        self.commit(batch)?;
        self.publish_vim(&state.active)
    }

    pub fn diff(&self, name: Option<String>, text: bool, as_json: bool) -> Result<()> {
        let active = self.state()?.active;
        let name = name
            .as_deref()
            .or(active.name.as_deref())
            .context("No active profile. Provide a name.")?;
        let source = if active.name.as_deref() == Some(name) {
            Some(&active.source_values)
        } else {
            active
                .underlay
                .as_ref()
                .filter(|layer| layer.profile.name.as_deref() == Some(name))
                .map(|layer| &layer.profile.source_values)
        };
        let p = self.load(name, true)?;
        let mut keys = self.expand(&p)?;
        keys.extend(p.files.keys().cloned());
        let mut rows = vec![];
        let mut budget: usize = 1024 * 1024;
        for key in keys {
            let stored = source
                .and_then(|values| values.get(&key))
                .cloned()
                .unwrap_or_else(|| p.files.get(&key).cloned());
            let live = self.examine(&key, false, p.effects.stack.is_some())?;
            let change = match status(&stored, &live) {
                "unchanged" => continue,
                "delete" => "missing",
                "add" => "extra",
                s => s,
            };
            let mut row = json!({"path":key,"status":change,"stored_mode":stored.as_ref().map(|b|b.mode),"live_mode":live.as_ref().map(|b|b.mode)});
            if text && budget > 0 && change != "mode changed" {
                let old = stored
                    .map(|b| self.bytes(&b.hash))
                    .transpose()?
                    .unwrap_or_default();
                let new = if live.is_some() {
                    let path = self.location(&key, false, p.effects.stack.is_some())?;
                    if path.is_symlink() {
                        fs::read_link(path)?.as_os_str().as_encoded_bytes().to_vec()
                    } else {
                        fs::read(path)?
                    }
                } else {
                    vec![]
                };
                if let Some(t) = text_change(&old, &new) {
                    budget = budget.saturating_sub(t.len());
                    row["text"] = json!(t);
                }
            }
            rows.push(row);
        }
        if as_json {
            println!("{}", json!({"name":name,"files":rows}));
        } else if rows.is_empty() {
            println!("No differences.");
        } else {
            for row in rows {
                println!(
                    "{} {}",
                    row["status"].as_str().unwrap(),
                    row["path"].as_str().unwrap()
                );
                if let Some(s) = row["text"].as_str() {
                    print!("{s}");
                }
            }
        }
        Ok(())
    }

    pub fn describe(&self, name: &str, p: &Profile, fav: bool) -> Result<Value> {
        let object = |h: &String| self.root.join("objects").join(h);
        let mut row = json!({"name":name,"fav":fav,"wm":p.wm,"overlay":p.overlay,"detail":format!("{:?} · {}",p.wm,p.wm.description()),
            "photo":p.preview.as_ref().map(object),"wall":p.effects.wallpaper.as_ref().map(object),
            "palette":p.effects.palette,"missing":p.missing(),"pos":"top","gap":10,"radius":8,"border":2,
            "source":p.source,"imported":p.effects.stack.is_some(),"files":p.files.keys().filter(|k|!k.starts_with("@home/")).collect::<Vec<_>>()});
        if p.effects.stack.is_some() {
            self.describe_hypr(p, &mut row)?;
        }
        Ok(row)
    }

    pub fn preview(&self, name: &str, path: Option<&Path>) -> Result<()> {
        let mut profile = self.load(name, true)?;
        profile.preview = path
            .map(|p| -> Result<_> { self.put(&fs::read(p)?) })
            .transpose()?;
        write(&self.manifest(name)?, &profile)
    }
}

impl Profile {
    pub fn new(wm: Desktop, sources: Vec<String>) -> Self {
        Self {
            version: 2,
            overlay: false,
            files: BTreeMap::new(),
            sources,
            wm,
            excludes: vec![],
            effects: Effects::default(),
            source: None,
            preview: None,
            requires: vec![],
        }
    }
}

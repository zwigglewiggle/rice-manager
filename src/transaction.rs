//! One journal for file profiles and trusted desktop sessions.
mod overlay;
use crate::{
    desktop::Desktop,
    hypr,
    reload::Effects,
    store::{Blob, Store, read, write},
};
use anyhow::{Context, Result, ensure};
use overlay::Underlay;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    borrow::Cow,
    collections::BTreeMap,
    fs::{self, File},
};

pub type Snapshot = BTreeMap<String, Option<Blob>>;

#[derive(Default, Serialize, Deserialize, Clone)]
pub struct Active {
    pub name: Option<String>,
    pub wm: Desktop,
    #[serde(default)]
    pub session_wm: Desktop,
    pub originals: Snapshot,
    // Source values for files normalized for a future activation. They are
    // valid until this profile is actually installed from the store.
    #[serde(default, skip_serializing_if = "Snapshot::is_empty")]
    pub source_values: Snapshot,
    #[serde(default)]
    pub effects: Effects,
    #[serde(default)]
    pub base: Effects,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underlay: Option<Box<Underlay>>,
}

impl Active {
    pub fn normalized_sources(profile: &crate::store::Profile, raw: &Snapshot) -> Snapshot {
        profile
            .files
            .iter()
            .filter_map(|(key, converted)| {
                let source = raw.get(key).cloned().flatten();
                (source.as_ref() != Some(converted)).then(|| (key.clone(), source))
            })
            .collect()
    }

    pub fn session(&self) -> Desktop {
        if self.session_wm == Desktop::Generic {
            self.wm
        } else {
            self.session_wm
        }
    }
    pub fn full(&self) -> bool {
        self.effects.stack.is_some() || self.base.stack.is_some()
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Change {
    pub target: Active,
    pub files: Snapshot,
    pub reload: Desktop,
    // Preserve the difference between restored local edits and saved values.
    #[serde(default, skip_serializing_if = "Snapshot::is_empty")]
    pub local_edits: Snapshot,
}

impl Change {
    pub fn record_edits(&mut self, expected: &Snapshot) {
        for (key, value) in &self.files {
            if self.target.originals.contains_key(key)
                && let Some(reference) = expected.get(key)
                && value != reference
            {
                self.local_edits.insert(key.clone(), reference.clone());
            }
        }
    }

    pub fn session_change(&self) -> bool {
        self.reload == Desktop::Hyprland && self.files.contains_key("hypr/hyprland.lua")
    }
}

#[derive(Default, Serialize, Deserialize, Clone)]
pub struct State {
    pub active: Active,
    pub undo: Option<Change>,
    // Includes outgoing paths that undo can still replace.
    #[serde(default)]
    pub expected: Snapshot,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Pending {
    pub state: State,
    pub rollback: Change,
    #[serde(default)]
    pub attempted: Effects,
}

// A scheduled switch may pause on this condition. Other errors must still
// propagate to the caller, including preflight and rollback failures.
#[derive(Debug)]
pub struct LocalChanges(pub Vec<String>);

impl std::fmt::Display for LocalChanges {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Local changes: {}\nUse rice-manager diff, update, backup or --force (creates a rescue backup).",
            self.0.join(", ")
        )
    }
}

impl std::error::Error for LocalChanges {}

pub enum Switch {
    Profile(String),
    Reset,
    ClearOverlay,
    Undo,
    Restore(String),
}

impl Store {
    pub fn state(&self) -> Result<State> {
        let path = self.root.join("state.json");
        if !path.try_exists()? {
            return Ok(State::default());
        }
        let mut state: State = read(&path)?;
        state.active.validate_overlay()?;
        // v1 did not distinguish profile type from session ownership.
        if state.active.name.is_some()
            && state.expected.is_empty()
            && state.active.session() == Desktop::Generic
            && let Some(last) = &state.undo
        {
            state.active.session_wm = last.reload;
        }
        Ok(state)
    }

    // Older stores did not persist expected values separately. Use the same
    // baseline for automatic retries, read-only plans and manual switches.
    pub fn expected_snapshot<'a>(&self, state: &'a State) -> Result<Cow<'a, Snapshot>> {
        if state.expected.is_empty()
            && let Some(name) = &state.active.name
        {
            let profile = self.load(name, false)?;
            return Ok(Cow::Owned(
                profile
                    .files
                    .into_iter()
                    .map(|(key, blob)| (key, Some(blob)))
                    .collect(),
            ));
        }
        Ok(Cow::Borrowed(&state.expected))
    }

    pub fn idle(&self) -> Result<()> {
        ensure!(
            !self.root.join("pending.json").try_exists()?,
            "Interrupted switch. Run rice-manager recover"
        );
        ensure!(
            !self.legacy_pending()?,
            "Interrupted legacy switch. Run rice-manager recover --files-only"
        );
        Ok(())
    }

    fn finish(&self, state: &State) -> Result<()> {
        write(&self.root.join("state.json"), state)?;
        self.publish_vim(&state.active)?;
        fs::remove_file(self.root.join("pending.json"))?;
        File::open(&self.root)?.sync_all()?;
        Ok(())
    }

    pub fn sample(&self, keys: &Snapshot, persist: bool, links: bool) -> Result<Snapshot> {
        keys.keys()
            .map(|k| Ok((k.clone(), self.examine(k, persist, links)?)))
            .collect()
    }

    pub fn verify_files(&self, files: &Snapshot, links: bool) -> Result<()> {
        for (key, b) in files {
            if links {
                self.location(key, false, true)?;
            } else {
                self.target(key)?;
            }
            for (i, _) in key.match_indices('/') {
                ensure!(!files.contains_key(&key[..i]), "Conflicting targets: {key}");
            }
            if let Some(b) = b {
                ensure!(links || !b.link, "Unexpected link: {key}");
                self.verify_blob(key, b)
                    .with_context(|| format!("Verifying {key}"))?;
            }
        }
        Ok(())
    }

    // Validate the entire target before replacing even one file.
    fn execute(&self, change: &Change, old: &Effects, files_only: bool) -> Result<()> {
        let effects = &change.target.effects;
        let links = change.target.full() || old.stack.is_some();
        self.verify_files(&change.files, links)?;
        if !files_only && change.session_change() {
            hypr::stop(old, effects)?;
        }
        for (key, b) in &change.files {
            if self.examine(key, false, links)? != *b {
                self.restore(key, b.as_ref(), links)
                    .with_context(|| format!("Restoring {key}"))?;
            }
        }
        if !files_only {
            if change.session_change()
                && let Some(stack) = &effects.stack
            {
                hypr::session::reload(stack)?;
            } else {
                change.reload.reload()?;
            }
            self.reload_apps(old, effects);
        }
        Ok(())
    }

    pub fn recover(&self, files_only: bool) -> Result<()> {
        self.rollback(files_only, None)
    }

    fn rollback(&self, files_only: bool, attempted: Option<&Snapshot>) -> Result<()> {
        let path = self.root.join("pending.json");
        if !path.try_exists()? {
            if self.legacy_pending()? {
                return self.recover_legacy(files_only);
            }
            println!("No pending switch.");
            return Ok(());
        }
        let pending: Pending = read(&path)?;
        if !files_only
            && pending.rollback.session_change()
            && (pending.rollback.target.full() || pending.attempted.stack.is_some())
        {
            crate::desktop::unlocked().context("Outside the session use recover --files-only")?;
        }
        let rollback = &pending.rollback;
        let links = rollback.target.full() || pending.attempted.stack.is_some();
        self.verify_files(&rollback.files, links)?;
        // A crash can leave a mixture of old and proposed values. Preserve any
        // later repairs, including chmod and deletions, before replaying the journal.
        let live = self.sample(&rollback.files, false, links)?;
        if live.iter().any(|(key, value)| {
            rollback.files.get(key) != Some(value)
                && attempted.and_then(|files| files.get(key)) != Some(value)
        }) {
            let files = self.sample(&rollback.files, true, links)?;
            ensure!(
                files == live,
                "Files changed during recovery. Try recover again."
            );
            self.rescue(&Change {
                files,
                ..rollback.clone()
            })?;
        }
        self.execute(rollback, &pending.attempted, files_only)
            .context("Recovery incomplete. Check files. Without a running desktop use rice-manager recover --files-only")?;
        self.finish(&pending.state)?;
        if files_only {
            println!(
                "Files restored without reloading the desktop. Restart or reload your session manually."
            );
        }
        Ok(())
    }

    fn prepare(&self, state: &State, switch: Switch) -> Result<Change> {
        let active = &state.active;
        let session = active.session();
        let restore_binding = matches!(switch, Switch::ClearOverlay | Switch::Undo);
        let mut next = match switch {
            Switch::ClearOverlay => active.clear_overlay().context("No active overlay")?,
            Switch::Reset => {
                ensure!(
                    active.name.is_some() || !active.originals.is_empty(),
                    "No profile is active"
                );
                Change {
                    target: Active {
                        effects: active.base.clone(),
                        base: active.base.clone(),
                        ..Active::default()
                    },
                    files: active.originals.clone(),
                    local_edits: Snapshot::new(),
                    reload: session,
                }
            }
            Switch::Profile(name) => {
                let profile = self.load(&name, true)?;
                let wm = profile.wm;
                let reload = if wm == Desktop::Generic { session } else { wm };
                if profile.overlay {
                    active.overlay(name, profile, reload)
                } else {
                    let mut files = active.originals.clone();
                    let mut originals = Snapshot::new();
                    let mut effects = profile.effects.clone();
                    if effects.stack.is_none() && reload == Desktop::Hyprland {
                        effects.stack = active.base.stack.clone();
                    }
                    let mut incoming: Snapshot = profile
                        .files
                        .iter()
                        .map(|(k, b)| (k.clone(), Some(b.clone())))
                        .collect();
                    // Only trusted full snapshots mirror entire managed subtrees.
                    if profile.effects.stack.is_some() {
                        for key in self.expand(&profile)? {
                            incoming.entry(key).or_insert(None);
                        }
                        for key in hypr::absent_files(&profile) {
                            incoming.entry(key).or_insert(None);
                        }
                    }
                    for (key, b) in incoming {
                        originals.insert(key.clone(), None);
                        files.insert(key, b);
                    }
                    Change {
                        target: Active {
                            name: Some(name),
                            wm,
                            session_wm: reload,
                            originals,
                            effects,
                            base: active.base.clone(),
                            underlay: None,
                            source_values: Snapshot::new(),
                        },
                        files,
                        local_edits: Snapshot::new(),
                        reload,
                    }
                }
            }
            Switch::Undo => state.undo.clone().context("Nothing to undo")?,
            Switch::Restore(id) => {
                let mut backup = self.read_backup(&id)?;
                // Restore original values for any additionally managed paths.
                for (key, b) in &active.originals {
                    backup.files.entry(key.clone()).or_insert_with(|| b.clone());
                }
                if backup.reload == Desktop::Generic {
                    backup.reload = session;
                }
                backup
            }
        };
        ensure!(
            session == Desktop::Generic || session == next.reload,
            "Run rice-manager reset in the previous session first"
        );
        if !restore_binding
            && next.target.name.is_some()
            && next.target.session() == Desktop::Generic
        {
            next.target.session_wm = next.reload;
        }
        next.target.validate_overlay()?;
        for hash in next.target.effects.assets() {
            self.bytes(hash)?;
        }
        self.verify_files(&next.files, active.full() || next.target.full())?;
        Ok(next)
    }

    pub fn apply(&self, switch: Switch, plan: bool, force: bool, json_output: bool) -> Result<()> {
        self.apply_reviewed(switch, plan, force, json_output, None)
    }

    pub fn apply_reviewed(
        &self,
        switch: Switch,
        plan: bool,
        force: bool,
        json_output: bool,
        reviewed: Option<&str>,
    ) -> Result<()> {
        self.idle()?;
        let state = self.state()?;
        let active = &state.active;
        let profile_switch = matches!(switch, Switch::Profile(_));
        let restore = matches!(switch, Switch::Restore(_));
        let mut next = self.prepare(&state, switch)?;
        let links = active.full() || next.target.full();
        let mut missing = next.reload.missing();
        if let Some(name) = &next.target.name {
            let profile = self.load(name, false)?;
            missing.extend(profile.missing());
        }
        missing.sort();
        missing.dedup();
        let expected = self.expected_snapshot(&state)?.into_owned();
        let live = self.sample(&next.files, false, links)?;
        let mut dirty = vec![];
        let mut rows = vec![];
        for (key, target) in &next.files {
            let now = &live[key];
            let changed = expected.get(key).is_some_and(|b| b != now)
                || (target.is_none() && now.is_some() && !expected.contains_key(key) && links);
            if changed {
                dirty.push(key.as_str());
            }
            let status = crate::profiles::status(now, target);
            rows.push(json!({"path":key,"status":status,"dirty":changed,"executable":target.as_ref().is_some_and(|b|b.mode&0o111!=0)}));
        }
        let schedule = if plan || reviewed.is_some() {
            self.schedule_report(&state, Some(&next.target))
        } else {
            Value::Null
        };
        let id = crate::store::digest(&serde_json::to_vec(&(&state, &next, &live, &schedule))?);
        ensure!(
            reviewed.is_none_or(|approved| approved == id),
            "Files or profile changed since review. Open the plan again."
        );
        let report = json!({"id":id,"name":next.target.name,"reload":next.reload,"mode":next.reload.description(),
            "missing":missing,"dirty":dirty,"files":rows,"full":next.session_change() && next.target.effects.stack.is_some(),
            "overlay":next.target.underlay.is_some(),"base_profile":next.target.base_name(),
            "schedule":schedule,"apps":next.target.effects.apps,"wallpaper":next.target.effects.backend});
        if plan {
            if json_output {
                println!("{report}");
            } else {
                if next.target.underlay.is_some() {
                    println!(
                        "Overlay on {}",
                        next.target.base_name().unwrap_or("the current files")
                    );
                }
                if let Some(hint) = schedule["hint"].as_str() {
                    println!("{hint}");
                }
                for row in &rows {
                    println!(
                        "{} {}{}",
                        row["status"].as_str().unwrap(),
                        row["path"].as_str().unwrap(),
                        if row["dirty"] == true {
                            " (local changes)"
                        } else {
                            ""
                        }
                    );
                }
                println!(
                    "Reload: {:?} ({})\nMissing: {missing:?}",
                    next.reload,
                    next.reload.description()
                );
            }
            return Ok(());
        }
        if !dirty.is_empty() && !force {
            return Err(LocalChanges(dirty.into_iter().map(str::to_owned).collect()).into());
        }
        ensure!(missing.is_empty(), "Missing: {missing:?}");
        self.preflight(&next, &active.effects)?;
        let before = self.sample(&next.files, true, links)?;
        ensure!(
            before == live,
            "Files changed during preflight. Review the plan again."
        );
        if profile_switch {
            next.target.adopt(active, &before, &expected)?;
        }
        let mut rollback = Change {
            target: active.clone(),
            files: before,
            reload: next.reload,
            local_edits: Snapshot::new(),
        };
        rollback.record_edits(&expected);
        if force || restore {
            self.rescue(&rollback)?;
        }
        let pending = Pending {
            state,
            rollback,
            attempted: next.target.effects.clone(),
        };
        write(&self.root.join("pending.json"), &pending)?;
        if let Err(error) = self.execute(&next, &pending.rollback.target.effects, false) {
            self.rollback(false, Some(&next.files)).with_context(|| {
                format!("{error:#}. Rollback incomplete. Run rice-manager recover")
            })?;
            return Err(error.context("Switch rolled back"));
        }
        // A partial switch must retain dirty tracking on untouched base files.
        let mut after = next.files;
        after.extend(next.local_edits);
        for (key, value) in expected {
            if next.target.originals.contains_key(&key) {
                after.entry(key).or_insert(value);
            }
        }
        let state = State {
            active: next.target,
            undo: Some(pending.rollback),
            expected: after,
        };
        self.finish(&state)
    }

    fn preflight(&self, change: &Change, old: &Effects) -> Result<()> {
        if change.session_change() {
            hypr::preflight(self, change, old)?;
        }
        if change.reload == Desktop::Niri && change.files.contains_key("niri/config.kdl") {
            let stage = tempfile::tempdir()?;
            for (key, blob) in &change.files {
                if key.starts_with("niri/")
                    && let Some(b) = blob
                {
                    crate::store::atomic(&stage.path().join(key), &self.bytes(&b.hash)?, b.mode)?;
                }
            }
            let cfg = stage.path().join("niri/config.kdl");
            if cfg.is_file() {
                crate::process::run(
                    "niri",
                    &["validate", "-c", cfg.to_str().context("Invalid path")?],
                )?;
            }
        }
        Ok(())
    }
}

pub fn references(value: &Value, marked: &mut std::collections::BTreeSet<String>) {
    match value {
        Value::Array(values) => {
            for v in values {
                references(v, marked)
            }
        }
        Value::Object(map) => {
            for v in map.values() {
                references(v, marked)
            }
        }
        Value::String(s) if s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()) => {
            marked.insert(s.clone());
        }
        _ => {}
    }
}

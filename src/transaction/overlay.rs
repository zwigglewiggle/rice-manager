//! A single replaceable overlay. The session's originals drive reset, while
//! covered values drive layer replacement and clear-overlay independently.
use super::{Active, Change, Snapshot};
use crate::{desktop::Desktop, store::Profile};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
pub struct Underlay {
    pub profile: Active,
    pub covered: Snapshot,
    #[serde(default, skip_serializing_if = "Snapshot::is_empty")]
    pub local_edits: Snapshot,
}

impl Active {
    pub fn validate_overlay(&self) -> Result<()> {
        if let Some(layer) = &self.underlay {
            ensure!(layer.profile.underlay.is_none(), "Nested overlay");
            ensure!(
                !layer.covered.is_empty()
                    && layer
                        .covered
                        .keys()
                        .chain(layer.profile.originals.keys())
                        .all(|key| self.originals.contains_key(key))
                    && self
                        .originals
                        .keys()
                        .all(|key| layer.covered.contains_key(key)
                            || layer.profile.originals.contains_key(key))
                    && layer
                        .local_edits
                        .keys()
                        .all(|key| layer.covered.contains_key(key)),
                "Incomplete overlay"
            );
        }
        Ok(())
    }

    pub fn base_name(&self) -> Option<&str> {
        self.underlay.as_ref()?.profile.name.as_deref()
    }

    pub(super) fn clear_overlay(&self) -> Option<Change> {
        let base = self.underlay.as_ref()?;
        Some(Change {
            target: base.profile.clone(),
            files: base.covered.clone(),
            local_edits: base.local_edits.clone(),
            reload: self.session(),
        })
    }

    pub(super) fn overlay(&self, name: String, p: Profile, reload: Desktop) -> Change {
        let mut next = self.clear_overlay().unwrap_or_else(|| Change {
            target: self.clone(),
            reload,
            files: Snapshot::new(),
            local_edits: Snapshot::new(),
        });
        let mut originals = next.target.originals.clone();
        let mut covered = Snapshot::new();
        for (key, blob) in p.files {
            originals.entry(key.clone()).or_insert(None);
            covered.insert(key.clone(), None);
            next.local_edits.remove(&key);
            next.files.insert(key, Some(blob));
        }
        let effects = p.effects.over(&next.target.effects);
        next.target = Active {
            name: Some(name),
            wm: p.wm,
            session_wm: reload,
            source_values: Snapshot::new(),
            originals,
            effects,
            base: self.base.clone(),
            underlay: Some(Box::new(Underlay {
                profile: next.target,
                covered,
                local_edits: Snapshot::new(),
            })),
        };
        next.reload = reload;
        next
    }

    // Only the second, persisted sample is suitable for future restoration.
    pub(super) fn adopt(
        &mut self,
        old: &Active,
        before: &Snapshot,
        expected: &Snapshot,
    ) -> Result<()> {
        for (key, original) in &mut self.originals {
            *original = old
                .originals
                .get(key)
                .or_else(|| before.get(key))
                .context("Incomplete profile originals")?
                .clone();
        }
        let Some(layer) = &mut self.underlay else {
            return Ok(());
        };
        for (key, covered) in &mut layer.covered {
            // On overlap, restore what lay under the first overlay, never
            // the outgoing overlay's temporary colour or configuration.
            let (value, wanted) = if let Some(previous) = &old.underlay
                && let Some(base) = previous.covered.get(key)
            {
                (base, previous.local_edits.get(key))
            } else {
                (
                    before.get(key).context("Incomplete overlay snapshot")?,
                    expected.get(key),
                )
            };
            *covered = value.clone();
            if let Some(wanted) = wanted
                && value != wanted
                && layer.profile.originals.contains_key(key)
            {
                layer.local_edits.insert(key.clone(), wanted.clone());
            }
        }
        Ok(())
    }

    pub fn rename_reference(&mut self, old: &str, new: Option<&str>) -> bool {
        let mut changed = false;
        if self.name.as_deref() == Some(old) {
            self.name = new.map(str::to_owned);
            changed = true;
        }
        if let Some(layer) = &mut self.underlay {
            changed |= layer.profile.rename_reference(old, new);
        }
        changed
    }
}

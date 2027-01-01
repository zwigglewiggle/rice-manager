//! Read-only timer information for the CLI and gallery. Never start a process
//! to inspect a plan, including on machines without a user systemd instance.
use super::{Blocked, MARKER, Plan, SERVICE, TIMER, now};
use crate::{
    store::{Store, read, write},
    transaction::{Active, State},
};
use anyhow::Result;
use serde_json::{Value, json};
use std::fs;

impl Store {
    pub(super) fn managed_timer(&self) -> Result<bool> {
        for name in [TIMER, SERVICE] {
            let path = self.target(&format!("systemd/user/{name}"))?;
            if !path.try_exists()? || !fs::read_to_string(path)?.starts_with(MARKER) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    // Only check the previously affected paths until the user resolves them.
    // The full transaction still verifies every file before it writes anything.
    pub(super) fn unresolved_paths<'a>(
        &self,
        block: &'a Blocked,
        state: &State,
    ) -> Result<Vec<&'a str>> {
        let expected = self.expected_snapshot(state)?;
        let mut unresolved = Vec::new();
        for path in &block.paths {
            let live = self.examine(path, false, state.active.full())?;
            if expected.get(path).unwrap_or(&None) != &live {
                unresolved.push(path.as_str());
            }
        }
        Ok(unresolved)
    }

    // This runs only after a successful explicit selection. Even if the first
    // tick of the period is late its choice cannot supersede the user's.
    pub fn record_manual_choice(&self) -> Result<()> {
        let config = self.root.join("schedule.json");
        if !config.try_exists()? {
            return Ok(());
        }
        let mut plan: Plan = read(&config)?;
        plan.validate()?;
        let changed = plan.blocked.take().is_some();
        if plan.includes(self.state()?.active.name.as_deref()) {
            let (day, clock) = now()?;
            if !plan.completed(day, &clock) {
                plan.handled = Some(plan.period(day, &clock));
                return write(&config, &plan);
            }
        }
        if changed {
            write(&config, &plan)?;
        }
        Ok(())
    }

    pub fn schedule_report(&self, state: &State, next: Option<&Active>) -> Value {
        self.timer_info(state, next).unwrap_or_else(|_| {
            json!({"status":"invalid", "hint":"Check the saved timer configuration or set up day and night again."})
        })
    }

    fn timer_info(&self, state: &State, next: Option<&Active>) -> Result<Value> {
        let active = next.unwrap_or(&state.active);
        let config = self.root.join("schedule.json");
        if !config.try_exists()? {
            return Ok(Value::Null);
        }
        let plan: Plan = read(&config)?;
        plan.validate()?;
        let (day, clock) = now()?;
        let mut report = json!({
            "day": plan.day, "night": plan.night, "morning": plan.morning, "evening": plan.evening,
            "target": plan.target(&clock), "handled": plan.handled, "blocked_paths": [],
            "status": "ready"
        });
        let (status, hint) = if !self.managed_timer()? {
            (
                "unavailable",
                "Timer units missing or unmanaged. Set up day and night again.",
            )
        } else if !plan.includes(active.name.as_deref()) {
            if active.underlay.is_some() {
                (
                    "overlay",
                    "Timer paused while this overlay is active. Remove it or schedule two overlays.",
                )
            } else {
                (
                    "outside_pair",
                    "Timer paused until you select a scheduled profile.",
                )
            }
        } else if next.is_none()
            && let Some(block) = &plan.blocked
            && block.period == plan.period(day, &clock)
        {
            let paths = self.unresolved_paths(block, state)?;
            if paths.is_empty() {
                return Ok(report);
            }
            report["blocked_paths"] = json!(paths);
            (
                "local_changes",
                "Timer paused by local edits. Review the paths with rice-manager diff before saving or reverting changes.",
            )
        } else {
            return Ok(report);
        };
        report["status"] = json!(status);
        report["hint"] = json!(hint);
        Ok(report)
    }
}

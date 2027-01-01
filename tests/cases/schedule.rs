use super::*;

const PAIR: &[&str] = &["schedule", "--day", "A", "--night", "B"];

fn setup() -> Home {
    let h = Home::new();
    h.pair();
    h.stub("systemctl", "exit 0");
    h.stub(
        "loginctl",
        r#"case "$*" in *Display*) echo 42;; *Active*) echo yes;; *LockedHint*) echo no;; esac"#,
    );
    h
}

// Set a fixed-offset zone with the requested local hour, far from the
// schedule boundaries. Keep the UTC date identical for day and evening.
fn zone(hour: i32) -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let utc_hour = (now.as_secs() / 3600 % 24) as i32;
    format!("UTC{:+}", utc_hour - hour)
}

fn at(h: &Home, hour: i32, args: &[&str]) -> String {
    h.run(
        args,
        &[
            ("TZ", &zone(hour)),
            ("XDG_SESSION_ID", "42"),
            ("DISPLAY", ":4"),
        ],
        true,
    )
}

fn info(h: &Home, hour: i32) -> Value {
    serde_json::from_str(&at(h, hour, &["schedule", "--json"])).unwrap()
}

#[test]
fn setup_explains_autostart_and_disabled_json_is_machine_readable() {
    let h = setup();
    let result = h.ok(PAIR);
    assert!(result.contains("rice-manager session-ready") && result.contains("autostart"));
    assert_eq!(info(&h, 12)["target"], "A");
    assert_eq!(info(&h, 22)["target"], "B");
    h.ok(&["schedule-off"]);
    assert_eq!(h.ok(&["schedule"]), "Disabled");
    assert_eq!(h.json(&["schedule", "--json"]), Value::Null);
    assert!(h.json(&["catalog"])["schedule"].is_null());
}

#[test]
fn previews_show_when_an_overlay_will_pause_the_timer_without_starting_it() {
    let h = setup();
    for name in ["Gold", "Mint"] {
        h.file("accent", name);
        h.ok(&["save", name, "--overlay", "accent"]);
    }
    h.ok(PAIR);
    let logged = fs::read(h.path("log")).unwrap();
    let unchanged = fs::read(h.store("schedule.json")).unwrap();
    let plan = h.json(&["plan", "Gold", "--json"]);
    assert_eq!(plan["schedule"]["status"], "overlay");
    assert!(h.ok(&["plan", "Gold"]).contains("Timer paused"));
    assert_eq!(h.json(&["catalog"])["schedule"]["status"], "ready");
    assert_eq!(fs::read(h.store("schedule.json")).unwrap(), unchanged);
    assert_eq!(fs::read(h.path("log")).unwrap(), logged);
    h.ok(&["use", "Gold"]);
    at(&h, 22, &["tick"]);
    assert_eq!(h.read("theme"), "A");
    assert_eq!(h.json(&["catalog"])["schedule"]["status"], "overlay");
    assert_eq!(
        h.json(&["plan", "--clear-overlay", "--json"])["schedule"]["status"],
        "ready"
    );
    assert_eq!(
        h.json(&["plan", "--reset", "--json"])["schedule"]["status"],
        "outside_pair"
    );
    h.ok(&["schedule", "--day", "Gold", "--night", "Mint"]);
    assert_eq!(h.json(&["catalog"])["schedule"]["status"], "ready");
    at(&h, 22, &["tick"]);
    assert_eq!(h.read("accent"), "Mint");
    assert_eq!(h.read("theme"), "A");
    assert_eq!(h.json(&["catalog"])["base_profile"], "A");
    // A migrated plan alone is not proof of an installed timer.
    fs::remove_file(h.cfg("systemd/user/rice-day-night.timer")).unwrap();
    assert_eq!(h.json(&["catalog"])["schedule"]["status"], "unavailable");
}

#[test]
fn local_edits_pause_the_timer_once_and_resolving_them_allows_catch_up() {
    let h = setup();
    h.stub("notify-send", "exit 1");
    h.ok(PAIR);
    h.file("theme", "my private edit");
    at(&h, 22, &["tick"]);
    assert_eq!(h.read("theme"), "my private edit");
    let status = info(&h, 22);
    assert_eq!(status["status"], "local_changes");
    assert_eq!(status["blocked_paths"], json!(["theme"]));
    let catalog: Value = serde_json::from_str(&at(&h, 22, &["catalog"])).unwrap();
    assert_eq!(catalog["schedule"]["status"], "local_changes");
    assert!(!status.to_string().contains("private"));
    let log = fs::read_to_string(h.path("log")).unwrap();
    assert_eq!(log.matches("notify-send ").count(), 1);
    assert!(!log.contains("private"));
    assert!(!h.store("pending.json").exists());
    assert_eq!(h.json(&["backups", "--json"]), json!([]));
    let before = fs::read(h.store("schedule.json")).unwrap();
    // An unresolved block must not even need another logind or IPC call.
    at(&h, 22, &["tick"]);
    assert_eq!(fs::read_to_string(h.path("log")).unwrap(), log);
    assert_eq!(fs::read(h.store("schedule.json")).unwrap(), before);
    h.ok(&["update"]);
    at(&h, 22, &["tick"]);
    assert_eq!(h.read("theme"), "B");
    assert_eq!(info(&h, 22)["status"], "ready");
    h.ok(&["use", "A"]);
    assert_eq!(h.read("theme"), "my private edit");
}

#[test]
fn an_explicit_choice_before_the_first_tick_wins_until_the_next_period() {
    let h = setup();
    h.ok(PAIR);
    at(&h, 12, &["use", "B"]);
    at(&h, 12, &["tick"]);
    assert_eq!(h.read("theme"), "B");
    at(&h, 22, &["tick"]);
    assert_eq!(h.read("theme"), "B");
    // Reconfiguring the timer deliberately re-evaluates the current period.
    h.ok(PAIR);
    at(&h, 12, &["tick"]);
    assert_eq!(h.read("theme"), "A");
    at(&h, 22, &["tick"]);
    assert_eq!(h.read("theme"), "B");
}

#[test]
fn a_new_phase_or_manual_choice_releases_a_stale_block() {
    let h = setup();
    h.ok(PAIR);
    h.file("theme", "private");
    at(&h, 12, &["tick"]);
    at(&h, 22, &["tick"]);
    assert_eq!(info(&h, 22)["status"], "local_changes");
    assert_eq!(info(&h, 12)["status"], "ready");
    at(&h, 22, &["use", "A", "--force"]);
    assert_eq!(info(&h, 22)["status"], "ready");
    at(&h, 22, &["tick"]);
    assert_eq!(h.read("theme"), "A");
}

#[test]
fn invalid_optional_schedule_does_not_prevent_manual_switches_or_hide_profiles() {
    let h = setup();
    fs::write(h.store("schedule.json"), b"{").unwrap();
    assert_eq!(h.json(&["catalog"])["schedule"]["status"], "invalid");
    assert_eq!(
        h.json(&["plan", "B", "--json"])["schedule"]["status"],
        "invalid"
    );
    h.ok(&["use", "B"]);
    assert_eq!(h.read("theme"), "B");
    assert_eq!(fs::read(h.store("schedule.json")).unwrap(), b"{");
    h.fail(&["tick"]);
}

#[test]
fn moving_the_clock_back_across_a_boundary_does_not_repeat_the_switch() {
    let h = setup();
    h.ok(&[
        "schedule", "--day", "A", "--night", "B", "--day-at", "03:00",
    ]);
    at(&h, 3, &["tick"]);
    at(&h, 2, &["tick"]);
    assert_eq!(h.read("theme"), "A");
    at(&h, 2, &["use", "B"]);
    at(&h, 3, &["tick"]);
    assert_eq!(h.read("theme"), "B", "repeated hour undid a manual choice");
    h.ok(PAIR);
    at(&h, 20, &["tick"]);
    at(&h, 19, &["tick"]);
    assert_eq!(h.read("theme"), "B");
}

#[test]
fn the_schedule_is_part_of_a_reviewed_switch_but_unrelated_ipc_errors_still_fail() {
    let h = setup();
    h.file("accent", "warm");
    h.ok(&["save", "Tint", "--overlay", "accent"]);
    let review = h.json(&["plan", "Tint", "--json"]);
    h.ok(PAIR);
    assert!(
        h.fail(&["use", "Tint", "--reviewed", review["id"].as_str().unwrap()])
            .contains("review")
    );
    assert_eq!(h.json(&["catalog"])["current"], "A");
    h.stub("loginctl", "exit 5");
    assert!(
        h.run(&["tick"], &[("TZ", &zone(22))], false)
            .contains("loginctl")
    );
    assert_eq!(info(&h, 22)["status"], "ready");
}

#[test]
fn a_locked_session_delays_a_dirty_overlay_without_touching_the_base() {
    let h = setup();
    for color in ["Day", "Night"] {
        h.file("palette", color);
        h.ok(&["save", color, "--overlay", "palette"]);
    }
    h.file("palette", "original");
    let saved_mode = fs::metadata(h.cfg("palette")).unwrap().permissions();
    h.ok(&["use", "Day"]);
    h.ok(&["schedule", "--day", "Day", "--night", "Night"]);
    h.stub("notify-send", "exit 0");
    h.file("theme", "local base edit");
    fs::remove_file(h.cfg("palette")).unwrap();
    h.stub(
        "loginctl",
        r#"case "$*" in *Display*) echo 42;; *) echo yes;; esac"#,
    );
    at(&h, 22, &["tick"]);
    assert_eq!(info(&h, 22)["status"], "ready");
    assert!(
        !fs::read_to_string(h.path("log"))
            .unwrap()
            .contains("notify-send")
    );
    h.stub(
        "loginctl",
        r#"case "$*" in *Display*) echo 42;; *Active*) echo yes;; *LockedHint*) echo no;; esac"#,
    );
    at(&h, 22, &["tick"]);
    assert_eq!(info(&h, 22)["blocked_paths"], json!(["palette"]));
    h.file("palette", "Day");
    fs::set_permissions(h.cfg("palette"), fs::Permissions::from_mode(0o755)).unwrap();
    at(&h, 22, &["tick"]);
    assert_eq!(info(&h, 22)["status"], "local_changes");
    fs::set_permissions(h.cfg("palette"), saved_mode).unwrap();
    at(&h, 22, &["tick"]);
    assert_eq!(h.read("palette"), "Night");
    assert_eq!(h.read("theme"), "local base edit");
    assert_eq!(
        fs::read_to_string(h.path("log"))
            .unwrap()
            .matches("notify-send ")
            .count(),
        1
    );
    h.ok(&["clear-overlay"]);
    assert_eq!(h.read("palette"), "original");
    assert!(h.fail(&["next"]).contains("theme"));
}

#[test]
fn legacy_snapshots_report_an_outstanding_block_without_repeated_switches() {
    let h = setup();
    let path = h.store("state.json");
    let mut state: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    state.as_object_mut().unwrap().remove("expected");
    fs::write(&path, state.to_string()).unwrap();
    h.ok(PAIR);
    h.file("theme", "local");
    at(&h, 22, &["tick"]);
    assert_eq!(info(&h, 22)["blocked_paths"], json!(["theme"]));
    let calls = fs::read(h.path("log")).unwrap();
    at(&h, 22, &["tick"]);
    assert_eq!(fs::read(h.path("log")).unwrap(), calls);
    h.file("theme", "A");
    at(&h, 22, &["tick"]);
    assert_eq!(h.read("theme"), "B");
}

#[test]
fn the_schedule_only_lists_paths_still_awaiting_review() {
    let h = setup();
    h.file("extra", "saved");
    h.ok(&["save", "C", "theme", "extra"]);
    h.ok(&["use", "C"]);
    h.ok(&["schedule", "--day", "C", "--night", "B"]);
    h.file("theme", "edited");
    h.file("extra", "edited");
    at(&h, 22, &["tick"]);
    assert_eq!(info(&h, 22)["blocked_paths"], json!(["extra", "theme"]));
    h.file("extra", "saved");
    assert_eq!(info(&h, 22)["blocked_paths"], json!(["theme"]));
    at(&h, 22, &["tick"]);
    assert_eq!(h.read("theme"), "edited");
    h.file("theme", "A");
    at(&h, 22, &["tick"]);
    assert_eq!(h.read("theme"), "B");
}

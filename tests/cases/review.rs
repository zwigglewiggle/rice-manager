use super::*;

#[test]
fn recover_preserves_manual_repairs_including_absence() {
    let h = Home::new();
    h.stub("swaymsg", "exit 1");
    h.file("a", "failed candidate");
    h.file("b", "failed candidate");
    h.ok(&["save", "S", "--wm", "sway", "a", "b"]);
    h.file("a", "good original");
    h.file("b", "good original");
    h.run(&["use", "S"], &[("SWAYSOCK", "fake")], false);
    assert!(h.store("pending.json").exists());
    h.file("a", "manual repair");
    fs::remove_file(h.cfg("b")).unwrap();
    h.ok(&["recover", "--files-only"]);
    assert_eq!(h.read("a"), "good original");
    assert_eq!(h.read("b"), "good original");
    let list = h.json(&["backups", "--json"]);
    let id = list
        .as_array()
        .unwrap()
        .last()
        .expect("pre-recovery rescue missing")
        .as_str()
        .unwrap();
    assert!(id.starts_with("rescue-"));
    h.ok(&["gc", "--prune"]);
    h.stub("swaymsg", "exit 0");
    h.run(&["restore", id], &[("SWAYSOCK", "stub")], true);
    assert_eq!(h.read("a"), "manual repair");
    assert!(!h.cfg("b").exists());
}

#[test]
fn timer_catches_up_and_session_variables_are_imported_selectively() {
    let h = Home::new();
    h.pair();
    h.stub("systemctl", "exit 0");
    h.run(
        &["schedule", "--day", "A", "--night", "B"],
        &[("SWAYSOCK", "example"), ("SECRET_VARIABLE", "hidden")],
        true,
    );
    let timer = h.read("systemd/user/rice-day-night.timer");
    assert!(timer.contains("Persistent=true") && timer.contains("OnActiveSec="));
    let calls = fs::read_to_string(h.path("log")).unwrap();
    assert!(
        calls
            .lines()
            .any(|s| s.contains("import-environment") && s.contains("SWAYSOCK"))
    );
    assert!(!calls.contains("SECRET_VARIABLE"));
}

#[test]
fn inspect_risky_or_unknown_entries() {
    let h = Home::new();
    h.file("git/config", "[core]\npager = sh -c 'echo demo'");
    h.file("kitty/kitty.conf", "launch --type=background sh -c echo");
    h.file("unfamiliar/theme", "theme");
    h.ok(&["save", "Risk", "git/", "kitty/", "unfamiliar/"]);
    h.ok(&["export", "Risk", "out"]);
    let info = h.json(&["inspect", "out", "--json"]);
    for row in info["files"].as_array().unwrap() {
        if row["path"] == "unfamiliar/theme" {
            assert!(row["warnings"].to_string().contains("not assessed"));
        } else {
            assert!(row["warnings"].to_string().contains("execution"), "{row}");
        }
    }
}
#[test]
fn block_user_tmpfiles_on_both_import_and_export() {
    let h = Home::new();
    h.file("user-tmpfiles.d/example.conf", "demo");
    h.ok(&["save", "T", "user-tmpfiles.d/"]);
    h.fail(&["export", "T", "bad"]);
    h.file("sample", "demo");
    h.ok(&["save", "P", "sample"]);
    h.ok(&["export", "P", "out"]);
    let manifest = h.path("out/rice.toml");
    let text = fs::read_to_string(&manifest)
        .unwrap()
        .replace("\"sample\"", "\"user-tmpfiles.d/example.conf\"");
    fs::write(manifest, text).unwrap();
    fs::create_dir(h.path("out/config/user-tmpfiles.d")).unwrap();
    fs::rename(
        h.path("out/config/sample"),
        h.path("out/config/user-tmpfiles.d/example.conf"),
    )
    .unwrap();
    h.fail(&["inspect", "out"]);
    h.fail(&["import", "out", "--name", "unsafe"]);
}

#[test]
fn diff_shows_control_bytes_without_terminal_interpretation() {
    let h = Home::new();
    h.file("text", "\x1b[31mred\x1b[0m\n");
    h.ok(&["save", "A", "text"]);
    h.file("text", "red\r\n");
    let text = h.ok(&["diff", "A", "--text"]);
    assert!(!text.contains('\x1b'), "raw escape");
    assert!(
        text.contains("\\x1b[31m"),
        "control silently dropped: {text}"
    );
    assert!(text.contains("\\r"));
}
#[test]
fn cleanup_is_opt_in_and_never_uses_backup_names_as_proof() {
    let h = Home::new();
    h.pair();
    h.ok(&["backup", "rescue-1234"]);
    for name in ["B", "A", "B"] {
        h.ok(&["use", name, "--force"]);
    }
    let before = h.json(&["backups", "--json"]);
    assert_eq!(before.as_array().unwrap().len(), 4);
    let dry = h.json(&["backups", "--keep-rescues", "1", "--json"]);
    assert_eq!(dry["remove"].as_array().unwrap().len(), 2);
    assert_eq!(before, h.json(&["backups", "--json"]));
    h.ok(&["backups", "--keep-rescues", "1", "--prune"]);
    let ids = h.json(&["backups", "--json"]);
    assert_eq!(ids.as_array().unwrap().len(), 2);
    assert!(ids.as_array().unwrap().contains(&json!("rescue-1234")));
}
#[test]
fn active_swaybg_asset_survives_failed_stop_and_cleanup() {
    let h = Home::new();
    h.stub("systemd-run", "exit 0");
    h.stub("systemctl", "exit 1");
    h.file("x", "plain");
    h.ok(&["save", "Plain", "x"]);
    h.file("x", "wall");
    fs::write(h.path("wall"), "independent image bytes").unwrap();
    h.ok(&[
        "save",
        "Image",
        "--wallpaper",
        "wall",
        "--backend",
        "swaybg",
        "x",
    ]);
    h.ok(&["use", "Image"]);
    let hash = h.json(&["catalog"])["items"][0]["wall"]
        .as_str()
        .unwrap()
        .to_string();
    h.ok(&["reset"]);
    h.ok(&["delete", "Image"]);
    h.ok(&["use", "Plain"]);
    h.ok(&["gc", "--prune"]);
    assert!(std::path::Path::new(&hash).exists());
    h.stub("systemctl", "exit 0");
    h.ok(&["reset"]);
    h.ok(&["gc", "--prune"]);
    assert!(!std::path::Path::new(&hash).exists());
}

#[test]
fn linked_directories_give_an_actionable_error() {
    let h = Home::new();
    h.file("stored/config", "native");
    symlink(h.cfg("stored"), h.cfg("kitty")).unwrap();
    let message = h.fail(&["save", "X", "kitty/"]);
    assert!(
        message.contains("Symlink") && message.contains("regular") && message.contains("kitty"),
        "{message}"
    );
}

#[test]
fn explicit_recovery_saves_even_a_repair_matching_the_candidate() {
    let h = Home::new();
    h.stub("swaymsg", "exit 1");
    h.file("file", "candidate");
    h.ok(&["save", "Failed", "--wm", "sway", "file"]);
    h.file("file", "before");
    h.run(&["use", "Failed"], &[("SWAYSOCK", "stub")], false);
    assert!(h.ok(&["backups"]).is_empty());
    h.file("file", "candidate");
    h.ok(&["recover", "--files-only"]);
    assert!(h.ok(&["backups"]).starts_with("rescue-"));
    assert_eq!(h.read("file"), "before");
}

#[test]
fn retries_a_stale_swaybg_unit_after_logout() {
    let h = Home::new();
    h.stub("systemd-run", "exit 0");
    h.stub(
        "systemctl",
        "case \"$*\" in *show*) echo not-found;; *) exit 1;; esac",
    );
    h.file("file", "contents");
    fs::write(h.path("bg"), "bg").unwrap();
    h.ok(&[
        "save",
        "Image",
        "--wallpaper",
        "bg",
        "--backend",
        "swaybg",
        "file",
    ]);
    h.ok(&["use", "Image"]);
    h.ok(&["use", "Image"]);
    assert_eq!(
        fs::read_to_string(h.path("log"))
            .unwrap()
            .matches("systemd-run ")
            .count(),
        2
    );
}

#[test]
fn schedule_refreshes_only_the_current_session_and_respects_disabled_timer() {
    let h = Home::new();
    h.pair();
    h.stub("systemctl", "exit 0");
    h.ok(&["session-ready"]);
    assert!(!h.path("log").exists());
    h.ok(&["schedule", "--day", "A", "--night", "B"]);
    h.run(
        &["session-ready"],
        &[
            ("DISPLAY", ":42"),
            ("I3SOCK", "stub"),
            ("NIRI_SOCKET", "stub"),
            ("SOME_KEY", "private"),
        ],
        true,
    );
    let log = fs::read_to_string(h.path("log")).unwrap();
    let line = log
        .lines()
        .find(|line| line.contains("import-environment"))
        .unwrap();
    for var in ["DISPLAY", "I3SOCK", "NIRI_SOCKET"] {
        assert!(line.contains(var));
    }
    assert!(log.contains("start --no-block rice-day-night.service"));
    assert!(!log.contains("SOME_KEY") && !log.contains("private"));
    assert!(
        !log.contains("import-environment\n"),
        "must never import the entire environment"
    );
    h.ok(&["schedule-off"]);
    let log = fs::read_to_string(h.path("log")).unwrap();
    h.ok(&["session-ready"]);
    assert_eq!(fs::read_to_string(h.path("log")).unwrap(), log);
}

#[test]
fn timer_keeps_xdg_directories_and_does_not_switch_a_different_session() {
    let h = Home::new();
    h.pair();
    h.stub("systemctl", "exit 0");
    h.stub(
        "loginctl",
        r#"case "$*" in *Display*) echo 9;; *Active*) echo yes;; *LockedHint*) echo no;; esac"#,
    );
    let args = ["schedule", "--day", "A", "--night", "B"];
    h.ok(&args);
    let service = h.read("systemd/user/rice-day-night.service");
    assert!(
        service.contains("XDG_CONFIG_HOME=") && service.contains("XDG_DATA_HOME="),
        "{service}"
    );
    for (day, night) in [("A", "B"), ("B", "A")] {
        h.ok(&["schedule", "--day", day, "--night", night]);
        h.run(&["tick"], &[("XDG_SESSION_ID", "8")], true);
        assert_eq!(h.read("theme"), "A");
    }
}

fn modular_session() -> Home {
    let h = Home::new();
    h.stub("loginctl", "echo no");
    for tool in [
        "hyprctl",
        "Hyprland",
        "timeout",
        "systemctl",
        "systemd-run",
        "setsid",
        "rofi",
        "hyprlock",
    ] {
        h.stub(tool, "exit 0");
    }
    let entry = "hypr/hyprland.lua";
    h.file("quickshell/ii/shell.qml", "// Fixture");
    for (name, shell) in [("Shell", "ii"), ("Bar", "modular")] {
        h.file(entry, name);
        h.ok(&["save", name, "--wm", "hyprland", entry]);
        let file = h.store(&format!("profiles/{name}.json"));
        let mut profile: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        profile["effects"]["stack"] = json!({"shell": shell, "polkit": false});
        fs::write(file, profile.to_string()).unwrap();
    }
    let env = [("HYPRLAND_INSTANCE_SIGNATURE", "fixture")];
    h.run(&["use", "Bar"], &env, true);
    fs::remove_file(h.path("log")).unwrap();
    h
}

#[test]
fn broken_quickshell_cannot_interrupt_a_working_modular_session() {
    let h = modular_session();
    h.stub("qs", "echo 'Qt symbol lookup error' >&2; exit 127");
    let env = [("HYPRLAND_INSTANCE_SIGNATURE", "fixture")];
    let entry = "hypr/hyprland.lua";
    let state = fs::read(h.store("state.json")).unwrap();
    h.run(&["plan", "Shell", "--json"], &env, true);
    assert!(!h.path("log").exists());
    let error = h.run(&["use", "Shell"], &env, false);
    let log = fs::read_to_string(h.path("log")).unwrap();
    assert!(!log.contains("systemctl --user stop"), "{log}");
    assert!(!log.contains("hyprctl reload"), "{log}");
    assert!(
        error.contains("RICE_QS") && error.contains("symbol lookup"),
        "{error}"
    );
    assert_eq!(h.read(entry), "Bar");
    assert_eq!(fs::read(h.store("state.json")).unwrap(), state);
    assert!(!h.store("pending.json").exists());
}

#[test]
fn quickshell_uses_a_fresh_scope_and_waits_for_the_previous_instance() {
    let h = modular_session();
    // Simulate systemd-run launching the new shell. IPC stops responding
    // before Quickshell releases its instance lock.
    h.stub(
        "timeout",
        r#"case " $* " in
        *" systemd-run --user --scope "*" setsid --fork "*" -n -c ii "*) : > "$HOME/alive";;
        *) exit 99;;
    esac"#,
    );
    h.stub(
        "qs",
        r#"case "$*" in
        --version) exit 0;;
        "-c ii ipc show") test -f "$HOME/alive";;
        "-c ii kill") /bin/rm "$HOME/alive"; : > "$HOME/stopping";;
        "-c ii list --json")
            if test -f "$HOME/stopping"; then
                /bin/rm "$HOME/stopping"
                echo '[{"pid":312}]'
            else
                echo 'No running instances for "shell.qml"'
            fi;;
        *) exit 99;;
    esac"#,
    );
    let env = [("HYPRLAND_INSTANCE_SIGNATURE", "fixture")];
    h.run(&["use", "Shell"], &env, true);
    assert!(h.path("alive").exists());
    h.run(&["undo"], &env, true);
    let log = fs::read_to_string(h.path("log")).unwrap();
    assert_eq!(log.matches("qs -c ii list --json").count(), 2, "{log}");
    assert!(!log.contains(" -d "), "{log}");
    assert!(!h.path("alive").exists() && !h.path("stopping").exists());
    assert_eq!(h.read("hypr/hyprland.lua"), "Bar");
}

#[test]
fn full_profiles_resolve_only_their_own_helpers() {
    let h = Home::new();
    h.file("file", "test");
    for tool in [
        "hyprctl",
        "Hyprland",
        "timeout",
        "loginctl",
        "systemctl",
        "systemd-run",
        "rofi",
        "hyprlock",
        "my shell",
        "my polkit",
    ] {
        h.stub(tool, "exit 1");
    }
    for (name, shell) in [("A", "ii"), ("B", "modular")] {
        h.ok(&["save", name, "--wm", "hyprland", "file"]);
        let path = h.store(&format!("profiles/{name}.json"));
        let mut profile: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        profile["effects"]["stack"] = json!({"shell": shell});
        fs::write(path, profile.to_string()).unwrap();
    }
    let report = |shell: &str, agent: &str| -> Value {
        let out = h.run(
            &["doctor", "--json"],
            &[
                ("HYPRLAND_INSTANCE_SIGNATURE", "fixture"),
                ("RICE_QS", shell),
                ("RICE_POLKIT_AGENT", agent),
            ],
            true,
        );
        serde_json::from_str::<Value>(&out).unwrap()["profiles"].clone()
    };
    let qs = h.path("my shell");
    let agent = h.path("my polkit");
    let profiles = report(qs.to_str().unwrap(), agent.to_str().unwrap());
    assert_eq!(profiles[0]["missing"], json!([]));
    assert_eq!(profiles[1]["missing"], json!([]));
    let invalid = report("relative path", agent.to_str().unwrap());
    assert!(invalid[0]["missing"].to_string().contains("RICE_QS"));
    assert_eq!(invalid[1]["missing"], json!([]));
    let invalid = report(qs.to_str().unwrap(), "relative path");
    assert_eq!(invalid[0]["missing"], json!([]));
    assert!(
        invalid[1]["missing"]
            .to_string()
            .contains("RICE_POLKIT_AGENT")
    );
    assert!(!h.path("log").exists(), "doctor must not run a helper");
}

#[test]
fn reset_before_migration_preserves_an_existing_native_undo() {
    use sha2::{Digest, Sha256};
    let h = Home::new();
    h.pair();
    let old = h.path(".local/share/rice");
    let profile = old.join("profiles/Legacy");
    let mut hashes = json!({});
    for (key, data) in [
        ("info.json", r#"{"name":"Legacy"}"#),
        ("home/.config/hypr/hyprland.lua", "-- demo"),
        ("home/.config/quickshell/ii/shell.qml", "// demo"),
        ("home/.config/illogical-impulse/config.json", "{}"),
        (
            "home/.local/state/quickshell/user/generated/colors.json",
            "{}",
        ),
    ] {
        let path = profile.join(key);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, data).unwrap();
        hashes[key] = json!(format!("{:x}", Sha256::digest(data)));
    }
    fs::write(profile.join("hashes.json"), hashes.to_string()).unwrap();
    fs::write(old.join("current.json"), r#""Legacy""#).unwrap();
    h.fail(&["migrate", "--dry-run"]);
    h.ok(&["reset"]);
    let review = h.json(&["migrate", "--dry-run", "--json"]);
    assert_eq!(review["undo_backup"], "pre-migration-undo");
    assert!(
        h.json(&["backups", "--json"])
            .as_array()
            .unwrap()
            .is_empty()
    );
    let committed = h.json(&[
        "migrate",
        "--reviewed",
        review["id"].as_str().unwrap(),
        "--json",
    ]);
    assert_eq!(review["profiles"], committed["profiles"]);
    assert_eq!(h.read("theme"), "baseline");
    h.ok(&["gc", "--prune"]);
    let backup: Value =
        serde_json::from_slice(&fs::read(h.store("backups/pre-migration-undo.json")).unwrap())
            .unwrap();
    assert_eq!(backup["target"]["name"], "A");
    let hash = backup["files"]["theme"]["hash"].as_str().unwrap();
    assert_eq!(fs::read(h.store("objects").join(hash)).unwrap(), b"A");
}

#[test]
fn verify_all_references_before_pruning_or_reporting_integrity() {
    let h = Home::new();
    h.pair();
    h.file("theme", "backup-only");
    h.ok(&["backup", "Saved"]);
    h.file("theme", "A");
    h.ok(&["use", "B"]);
    h.ok(&["reset"]);
    let backup: Value =
        serde_json::from_slice(&fs::read(h.store("backups/Saved.json")).unwrap()).unwrap();
    let hash = backup["files"]["theme"]["hash"].as_str().unwrap();
    let object = h.store("objects").join(hash);
    let orphan = h.store("objects").join("f".repeat(64));
    fs::write(&orphan, "orphan").unwrap();
    fs::write(&object, "corrupt").unwrap();
    h.ok(&["check", "A"]);
    assert!(h.fail(&["check"]).contains("Saved"));
    h.fail(&["gc", "--prune"]);
    assert!(
        orphan.exists(),
        "cleanup started before the entire store was verified"
    );
    fs::write(object, "backup-only").unwrap();
    let report = h.json(&["check", "--json"]);
    assert_eq!(report["profiles"], json!(["A", "B"]));
    assert_eq!(report["backups"], json!(["Saved"]));
    assert!(report["objects"].as_u64().unwrap() >= 4);
    h.ok(&["gc", "--prune"]);
    assert!(!orphan.exists());
}

#[test]
fn integrity_covers_underlay_and_undo_but_not_hexadecimal_profile_names() {
    let h = Home::new();
    let hex = "f".repeat(64);
    h.file("theme", "before");
    h.ok(&["save", &hex, "theme"]);
    h.file("accent", "over");
    h.ok(&["save", "Tint", "--overlay", "accent"]);
    h.file("theme", "outside");
    h.ok(&["use", &hex]);
    h.ok(&["use", "Tint"]);
    let data: Value = serde_json::from_slice(&fs::read(h.store("state.json")).unwrap()).unwrap();
    let hash = data["active"]["underlay"]["profile"]["originals"]["theme"]["hash"]
        .as_str()
        .unwrap();
    h.ok(&["check"]);
    fs::write(h.store("objects").join(hash), "corrupt").unwrap();
    h.fail(&["check"]);
    h.fail(&["gc", "--prune"]);
}

#[test]
fn timer_switches_once_per_period_and_respects_a_manual_choice() {
    let h = Home::new();
    h.pair();
    h.stub("systemctl", "exit 0");
    h.stub(
        "loginctl",
        r#"case "$*" in *Display*) echo 42;; *Active*) echo yes;; *LockedHint*) echo no;; esac"#,
    );
    let schedule = ["schedule", "--day", "A", "--night", "B"];
    // Select the starting profile before enabling the timer. A selection
    // after setup is an explicit override, even before the first tick.
    h.ok(&["use", "A"]);
    h.ok(&schedule);
    h.ok(&["tick"]);
    let due = h.read("theme");
    let other = if due == "A" { "B" } else { "A" };
    h.ok(&["use", other]);
    h.ok(&["tick"]);
    assert_eq!(h.read("theme"), other, "timer overrode a manual switch");
    // Renaming keeps the handled period. A new schedule applies immediately.
    h.ok(&["rename", &due, "Renamed"]);
    h.ok(&["tick"]);
    assert_eq!(h.read("theme"), other);
    h.ok(&["rename", "Renamed", &due]);
    h.ok(&schedule);
    h.ok(&["tick"]);
    assert_eq!(h.read("theme"), due);
}

#[test]
fn inspect_flags_indirect_commands_in_known_configurations() {
    let h = Home::new();
    let risky = [
        ("git/config", "[alias]\nst = !demo"),
        ("git/hooks.inc", "[core]\nhooksPath = /tmp/demo"),
        ("kitty/kitty.conf", "map f1 launch demo"),
        ("kitty/session.conf", "startup_session demo"),
        ("kitty/watch.conf", "watcher demo"),
        ("waybar/config", "{\"clock\": {\"on-click\": \"demo\"}}"),
        (
            "rofi/config.rasi",
            "configuration { run-command: \"demo\"; }",
        ),
    ];
    for (path, text) in risky {
        h.file(path, text);
    }
    h.file("git/plain", "[user]\nname = demo");
    h.file("kitty/theme.conf", "background #112233");
    h.ok(&["save", "Risk", "git/", "kitty/", "waybar/", "rofi/"]);
    h.ok(&["export", "Risk", "out"]);
    let info = h.json(&["inspect", "out", "--json"]);
    let files = info["files"].as_array().unwrap();
    let warnings =
        |path: &str| files.iter().find(|row| row["path"] == path).unwrap()["warnings"].to_string();
    for (path, _) in risky {
        assert!(warnings(path).contains("execution"), "{path}");
    }
    // Git has too many command keys for a missing warning to mean anything.
    assert!(warnings("git/plain").contains("not assessed"));
    assert_eq!(warnings("kitty/theme.conf"), "[]");
}

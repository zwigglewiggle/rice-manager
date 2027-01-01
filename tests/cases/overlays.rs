use super::*;

#[test]
fn community_overlays_preserve_base_and_replace_each_other() {
    let h = Home::new();
    h.file("layout", "desktop");
    h.file("kitty/current-theme.conf", "base colors");
    h.ok(&["save", "Desktop", "layout", "kitty/"]);
    h.file("layout", "original");
    h.file("kitty/current-theme.conf", "original colors");
    h.ok(&["use", "Desktop"]);
    for name in ["tidal", "plum-dusk"] {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("community")
            .join(name);
        h.ok(&["import", path.to_str().unwrap()]);
    }
    h.ok(&["use", "Tidal Glass"]);
    assert_eq!(h.read("layout"), "desktop");
    h.ok(&["use", "Plum Dusk"]);
    assert_eq!(h.json(&["catalog"])["base_profile"], "Desktop");
    h.ok(&["rename", "Desktop", "Desk"]);
    h.fail(&["delete", "Desk"]);
    let plan = h.json(&["plan", "--clear-overlay", "--json"]);
    assert_eq!(plan["name"], "Desk");
    h.ok(&["clear-overlay"]);
    assert_eq!(h.read("kitty/current-theme.conf"), "base colors");
    assert!(!h.cfg("rofi/rice.rasi").exists());
    assert_eq!(h.read("layout"), "desktop");
    h.ok(&["undo"]);
    assert_eq!(h.json(&["catalog"])["current"], "Plum Dusk");
    h.ok(&["reset"]);
    assert_eq!(h.read("layout"), "original");
    assert_eq!(h.read("kitty/current-theme.conf"), "original colors");
}

#[test]
fn overlay_is_portable_and_tracks_untouched_base_edits() {
    let h = Home::new();
    h.file("accent", "green");
    h.ok(&["save", "Mint", "--overlay", "accent"]);
    h.ok(&["export", "Mint", "out"]);
    assert_eq!(h.json(&["inspect", "out", "--json"])["overlay"], true);
    h.ok(&["import", "out", "--name", "Layer"]);
    h.file("accent", "before");
    h.pair();
    h.file("theme", "unsaved base");
    h.ok(&["use", "Layer"]);
    assert_eq!(h.read("theme"), "unsaved base");
    assert_eq!(h.read("accent"), "green");
    h.fail(&["reset"]);
    h.file("accent", "unsaved layer");
    h.fail(&["clear-overlay"]);
    h.ok(&["clear-overlay", "--force"]);
    assert_eq!(h.read("accent"), "before");
    h.fail(&["use", "B"]);
    h.ok(&["update", "A"]);
    h.ok(&["use", "B"]);
}

#[test]
fn replacing_a_disjoint_overlay_restores_only_the_previous_layer() {
    let h = Home::new();
    h.pair();
    h.file("a", "mint");
    h.file("b", "peach");
    for (name, key) in [("Mint", "a"), ("Peach", "b")] {
        h.ok(&["save", name, "--overlay", key]);
    }
    h.file("a", "old accent");
    fs::remove_file(h.cfg("b")).unwrap();
    let plan = h.json(&["plan", "Mint", "--json"]);
    assert_eq!(plan["overlay"], true);
    assert_eq!(plan["base_profile"], "A");
    assert_eq!(plan["files"].as_array().unwrap().len(), 1);
    h.ok(&["use", "Mint"]);
    h.ok(&["use", "Peach"]);
    assert_eq!(h.read("a"), "old accent");
    assert_eq!(h.read("b"), "peach");
    h.ok(&["backup", "layered"]);
    h.ok(&["use", "B"]);
    assert!(!h.cfg("b").exists());
    h.ok(&["rename", "A", "Base"]);
    h.ok(&["gc", "--prune"]);
    h.ok(&["restore", "layered"]);
    assert_eq!(h.read("theme"), "A");
    assert_eq!(h.read("b"), "peach");
    assert_eq!(h.json(&["catalog"])["base_profile"], "Base");
    h.ok(&["clear-overlay"]);
    assert!(!h.cfg("b").exists());
    assert_eq!(h.read("a"), "old accent");
    h.ok(&["reset"]);
    assert_eq!(h.read("theme"), "baseline");
}

#[test]
fn overlay_carries_a_dirty_base_through_clear_undo_and_rescue() {
    let h = Home::new();
    h.file("theme", "overlay value");
    h.ok(&["save", "Tint", "--overlay", "theme"]);
    h.pair();
    h.file("theme", "local base edit");
    h.fail(&["use", "Tint"]);
    h.ok(&["use", "Tint", "--force"]);
    h.fail(&["update", "A"]);
    h.ok(&["clear-overlay"]);
    assert_eq!(h.read("theme"), "local base edit");
    h.fail(&["use", "B"]);
    h.ok(&["undo", "--force"]);
    h.ok(&["reset"]);
    assert_eq!(h.read("theme"), "baseline");
}

#[test]
fn saving_a_layer_by_default_is_portable_and_refreshes_only_its_sources() {
    let h = Home::new();
    h.file("dir/theme", "accent");
    h.run(
        &["save", "Tint", "--overlay", "dir/"],
        &[("SWAYSOCK", "fake")],
        true,
    );
    let meta = h.json(&["catalog"]);
    assert_eq!(meta["items"][0]["wm"], "generic");
    assert_eq!(meta["items"][0]["overlay"], true);
    h.file("dir/theme", "before");
    h.pair();
    h.ok(&["use", "Tint"]);
    h.file("dir/theme", "changed");
    h.file("dir/new", "extra");
    h.ok(&["update"]);
    h.ok(&["clear-overlay"]);
    assert_eq!(h.read("dir/theme"), "before");
    assert_eq!(h.read("dir/new"), "extra");
    assert_eq!(h.json(&["catalog"])["current"], "A");
    h.ok(&["use", "Tint"]);
    assert_eq!(h.read("dir/theme"), "changed");
    h.ok(&["delete", "Tint", "--force"]);
    assert_eq!(h.json(&["catalog"])["current"], "A");
    assert_eq!(h.read("theme"), "A");
}

#[test]
fn layer_without_a_base_and_overlay_rescue_restore_exact_values() {
    let h = Home::new();
    h.file("accent", "green");
    h.ok(&["save", "Tint", "--overlay", "accent"]);
    h.file("accent", "blue");
    h.ok(&["use", "Tint"]);
    h.ok(&["clear-overlay"]);
    assert!(h.json(&["catalog"])["current"].is_null());
    assert_eq!(h.read("accent"), "blue");
    h.fail(&["clear-overlay"]);
    h.pair();
    h.ok(&["use", "Tint"]);
    h.file("accent", "user color");
    h.ok(&["clear-overlay", "--force"]);
    let rescue = h.ok(&["backups"]);
    h.ok(&["use", "B"]);
    h.ok(&["gc", "--prune"]);
    h.ok(&["restore", &rescue]);
    assert_eq!(h.read("theme"), "A");
    assert_eq!(h.read("accent"), "user color");
    h.fail(&["clear-overlay"]);
    h.ok(&["clear-overlay", "--force"]);
    assert_eq!(h.read("accent"), "blue");
}

#[test]
fn an_overlay_does_not_restart_the_base_wallpaper() {
    let h = Home::new();
    h.stub("systemd-run", "exit 0");
    h.stub("systemctl", "exit 0");
    h.file("theme", "base");
    fs::write(h.path("bg"), "image").unwrap();
    h.ok(&[
        "save",
        "Base",
        "--wallpaper",
        "bg",
        "--backend",
        "swaybg",
        "theme",
    ]);
    h.file("accent", "green");
    h.ok(&["save", "Tint", "--overlay", "accent"]);
    h.ok(&["use", "Base"]);
    h.ok(&["use", "Tint"]);
    h.ok(&["clear-overlay"]);
    let calls = fs::read_to_string(h.path("log")).unwrap();
    assert_eq!(calls.lines().count(), 1, "{calls}");
    h.ok(&["reset"]);
    assert!(
        fs::read_to_string(h.path("log"))
            .unwrap()
            .contains("--user stop")
    );
}

#[test]
fn clear_restores_the_original_desktop_binding() {
    let h = Home::new();
    h.pair();
    h.stub("swaymsg", "exit 0");
    h.file("accent", "green");
    h.ok(&["save", "Tint", "--overlay", "--wm", "sway", "accent"]);
    h.run(&["use", "Tint"], &[("SWAYSOCK", "stub")], true);
    h.run(&["clear-overlay"], &[("SWAYSOCK", "stub")], true);
    assert_eq!(h.json(&["plan", "B", "--json"])["reload"], "generic");
    h.ok(&["reset"]);
}

#[test]
fn incomplete_overlay_metadata_cannot_cause_a_panic_or_change_files() {
    let h = Home::new();
    h.pair();
    h.file("accent", "green");
    h.ok(&["save", "Tint", "--overlay", "accent"]);
    h.ok(&["use", "Tint"]);
    let path = h.store("state.json");
    let mut state: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    state["active"]["originals"]
        .as_object_mut()
        .unwrap()
        .remove("theme");
    fs::write(&path, state.to_string()).unwrap();
    let message = h.fail(&["use", "Tint"]);
    assert!(message.contains("Incomplete overlay"), "{message}");
    h.fail(&["reset"]);
    assert_eq!(h.read("theme"), "A");
    assert_eq!(h.read("accent"), "green");
}

#[test]
fn cycling_skips_overlays_and_starts_at_the_underlying_profile() {
    let h = Home::new();
    h.pair();
    h.file("accent", "green");
    for name in ["ATint", "ZTint"] {
        h.ok(&["save", name, "--overlay", "accent"]);
    }
    h.file("accent", "original");
    for (command, expected) in [("next", "B"), ("prev", "A")] {
        h.ok(&[command]);
        assert_eq!(h.read("theme"), expected);
        assert_eq!(h.read("accent"), "original");
    }
    h.ok(&["use", "ZTint"]);
    h.ok(&["next"]);
    assert_eq!(h.read("theme"), "B");
    assert_eq!(h.read("accent"), "original");
    h.ok(&["use", "ZTint"]);
    h.file("accent", "edited");
    assert!(h.fail(&["prev"]).contains("accent"));
    h.file("accent", "green");
    h.ok(&["prev"]);
    assert_eq!(h.read("theme"), "A");
    h.ok(&["reset"]);
    h.ok(&["use", "ATint"]);
    h.ok(&["next"]);
    assert_eq!(h.read("theme"), "A");
    h.ok(&["reset"]);
    h.ok(&["use", "ATint"]);
    h.ok(&["prev"]);
    assert_eq!(h.read("theme"), "B");
}

#[test]
fn cycling_an_overlay_only_collection_does_not_change_any_files() {
    let h = Home::new();
    h.file("accent", "green");
    h.ok(&["save", "Tint", "--overlay", "accent"]);
    h.file("accent", "original");
    for command in ["next", "prev"] {
        assert!(h.fail(&[command]).contains("base profile"));
        assert_eq!(h.read("accent"), "original");
    }
}

#[test]
fn cycling_respects_the_session_binding_through_a_generic_overlay() {
    let h = Home::new();
    h.stub("swaymsg", r#"echo '[{"success":true}]'"#);
    for (name, wm) in [("A", "sway"), ("B", "i3"), ("C", "generic")] {
        h.file("layout", name);
        h.ok(&["save", name, "--wm", wm, "layout"]);
    }
    h.file("accent", "mint");
    h.ok(&["save", "Tint", "--overlay", "accent"]);
    let env = [("SWAYSOCK", "stub")];
    h.run(&["use", "A"], &env, true);
    h.run(&["use", "Tint"], &env, true);
    h.run(&["next"], &env, true);
    assert_eq!(h.read("layout"), "C");
    h.run(&["prev"], &env, true);
    assert_eq!(h.read("layout"), "A");
}

#[test]
fn older_snapshots_keep_dirty_flags_when_a_backup_or_rescue_is_restored() {
    for rescue in [false, true] {
        let h = Home::new();
        h.pair();
        h.file("accent", "over");
        h.ok(&["save", "Tint", "--overlay", "accent"]);
        let path = h.store("state.json");
        let mut state: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        state.as_object_mut().unwrap().remove("expected");
        fs::write(path, state.to_string()).unwrap();
        h.file("theme", "my unsaved changes");
        if rescue {
            h.ok(&["use", "Tint", "--force"]);
        } else {
            h.ok(&["backup", "Saved"]);
        }
        let backup = h.ok(&["backups"]);
        h.ok(&["use", "B", "--force"]);
        h.ok(&["gc", "--prune"]);
        h.ok(&["restore", &backup]);
        assert_eq!(h.read("theme"), "my unsaved changes");
        assert_eq!(
            h.json(&["plan", "B", "--json"])["dirty"],
            json!(["theme"]),
            "restore of {backup} forgot which edits were local"
        );
        assert!(h.fail(&["use", "B"]).contains("theme"));
    }
}

use sha2::{Digest, Sha256};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    process::Command,
};

#[test]
fn import_switch_rollback_and_undo_without_an_external_manager() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let root = home.join(".local/share/rice");
    let profile = root.join("profiles/Example");
    let bin = home.join("bin");
    fs::create_dir(&bin).unwrap();
    let fake = bin.join("fake");
    fs::write(&fake,r#"#!/bin/sh
case "${0##*/}" in
 Hyprland) touch "$HOME/evaluated";echo 'config ok';;
 loginctl) if test -f "$HOME/locked";then echo yes;else echo no;fi;;
 hyprctl) if test "$1" = configerrors && test -f "$HOME/reject";then rm "$HOME/reject";echo rejected;fi;;
 qs) exit 0;;
 *) exit 99;;
esac
"#).unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o700)).unwrap();
    for name in ["qs", "Hyprland", "hyprctl", "loginctl", "rice"] {
        symlink("fake", bin.join(name)).unwrap();
    }
    let mut manifest = serde_json::Map::new();
    for (key, value) in [
        (
            "info.json",
            r#"{"name":"Example","wallpaper":"wallpaper.jpg"}"#,
        ),
        ("wallpaper.jpg", "synthetic image"),
        ("home/.config/hypr/hyprland.lua", "-- config"),
        ("home/.config/hypr/monitors.conf", "foreign"),
        ("home/.config/hypr/hyprlock.conf", "new"),
        ("home/.config/illogical-impulse/config.json", "{}"),
        ("home/.config/quickshell/ii/shell.qml", "// example"),
        (
            "home/.local/state/quickshell/user/generated/colors.json",
            "{}",
        ),
        ("home/.config/quickshell/ii/assets/icons/item", "icon"),
    ] {
        let path = profile.join(key);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, value).unwrap();
        manifest.insert(
            key.to_owned(),
            format!("{:x}", Sha256::digest(value)).into(),
        );
    }
    symlink(
        "item",
        profile.join("home/.config/quickshell/ii/assets/icons/link"),
    )
    .unwrap();
    manifest.insert(
        "home/.config/quickshell/ii/assets/icons/link".into(),
        "link item".into(),
    );
    fs::write(
        profile.join("hashes.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
    fs::write(root.join("current.json"), r#""Example""#).unwrap();
    assert!(
        Command::new("cp")
            .arg("-a")
            .arg(profile.join("home/."))
            .arg(home)
            .status()
            .unwrap()
            .success()
    );
    let lock = home.join(".config/hypr/hyprlock.conf");
    let monitor = home.join(".config/hypr/monitors.conf");
    fs::write(&lock, "old").unwrap();
    fs::write(&monitor, "local").unwrap();
    let cli = |args: &[&str], ok: bool| {
        let result = Command::new(env!("CARGO_BIN_EXE_rice-manager"))
            .env_clear()
            .env("HOME", home)
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .env("HYPRLAND_INSTANCE_SIGNATURE", "example")
            .args(args)
            .output()
            .unwrap();
        assert_eq!(
            result.status.success(),
            ok,
            "{:?}: {}",
            args,
            String::from_utf8_lossy(&result.stderr)
        );
        String::from_utf8(result.stdout).unwrap()
    };
    assert!(cli(&["list"], true).is_empty());
    let native = home.join(".local/share/rice-manager");
    let preview: serde_json::Value =
        serde_json::from_str(&cli(&["migrate", "--dry-run", "--json"], true)).unwrap();
    assert_eq!(preview["dry_run"], true);
    assert_eq!(preview["current"], "Example");
    assert_eq!(preview["profiles"], serde_json::json!(["Example"]));
    assert_eq!(preview["dirty"], serde_json::json!(["hypr/hyprlock.conf"]));
    assert!(!native.exists(), "a preview must leave no store behind");
    let id = preview["id"].as_str().unwrap();
    fs::write(&lock, "edit after preview").unwrap();
    cli(&["migrate", "--reviewed", id], false);
    assert_eq!(fs::read(&lock).unwrap(), b"edit after preview");
    assert!(!native.join("migration.json").exists());
    assert!(
        fs::read_dir(native.join("objects"))
            .unwrap()
            .next()
            .is_none()
    );
    fs::write(&lock, "old").unwrap();
    let migration = cli(&["import-rice", "--reviewed", id], true);
    assert!(migration.contains("hypr/hyprlock.conf") && migration.contains("pre-migration"));
    assert_eq!(cli(&["list"], true), "Example\n");
    let after_import: serde_json::Value =
        serde_json::from_str(&cli(&["plan", "Example", "--json"], true)).unwrap();
    assert_eq!(
        after_import["dirty"],
        serde_json::json!(["hypr/hyprlock.conf"])
    );
    let compared: serde_json::Value =
        serde_json::from_str(&cli(&["diff", "--json"], true)).unwrap();
    assert_eq!(compared["files"].as_array().unwrap().len(), 1, "{compared}");
    assert_eq!(compared["files"][0]["path"], "hypr/hyprlock.conf");
    cli(&["use", "Example"], false);
    assert_eq!(fs::read(&lock).unwrap(), b"old");
    assert!(
        !home.join("evaluated").exists(),
        "migration and plan ran Lua"
    );
    fs::write(home.join("locked"), "").unwrap();
    cli(&["use", "Example", "--force"], false);
    fs::remove_file(home.join("locked")).unwrap();
    fs::write(home.join("reject"), "").unwrap();
    cli(&["use", "Example", "--force"], false);
    assert_eq!(fs::read(&lock).unwrap(), b"old");
    assert!(!root.join("pending").exists());
    cli(&["use", "Example", "--force"], true);
    assert_eq!(fs::read(&lock).unwrap(), b"new");
    assert_eq!(fs::read(&monitor).unwrap(), b"local");
    cli(&["undo"], true);
    assert_eq!(fs::read(&lock).unwrap(), b"old");
    cli(&["favorite", "Example"], true);
    let catalog: serde_json::Value = serde_json::from_str(&cli(&["catalog"], true)).unwrap();
    assert_eq!(catalog["items"][0]["fav"], true);
    let data = home.join(".local/share/rice-manager");
    let data_file = data.join("profiles/Example.json");
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(data_file).unwrap()).unwrap();
    assert_eq!(manifest["version"], 2);
    assert_eq!(
        manifest["files"]["quickshell/ii/assets/icons/link"]["link"],
        true
    );
    assert_eq!(
        fs::read_link(home.join(".config/quickshell/ii/assets/icons/link")).unwrap(),
        std::path::Path::new("item")
    );
    fs::remove_file(profile.join("home/.config/quickshell/ii/assets/icons/link")).unwrap();
    symlink(
        "../../../../../../../../outside",
        profile.join("home/.config/quickshell/ii/assets/icons/link"),
    )
    .unwrap();
    cli(&["import-rice"], false);
    // A migrated profile remains usable independently of the source tree.
    cli(&["check", "Example"], true);
    fs::write(&lock, "unsaved").unwrap();
    let extra = home.join(".config/hypr/new.txt");
    fs::write(&extra, "added").unwrap();
    cli(&["use", "Example"], false);
    assert_eq!(fs::read(&lock).unwrap(), b"unsaved");
    assert_eq!(fs::read(&extra).unwrap(), b"added");
    let report: serde_json::Value =
        serde_json::from_str(&cli(&["plan", "Example", "--json"], true)).unwrap();
    assert_eq!(report["dirty"].as_array().unwrap().len(), 2);
    cli(&["use", "Example", "--force"], true);
    assert!(!extra.exists());
    cli(&["undo"], true);
    assert_eq!(fs::read(&extra).unwrap(), b"added");
    let hash = manifest["files"]["quickshell/ii/assets/icons/item"]["hash"]
        .as_str()
        .unwrap();
    fs::write(data.join("objects").join(hash), "broken").unwrap();
    cli(&["use", "Example"], false);
    // A fresh store still rejects a linked source that escapes the tree.
    fs::rename(&data, home.join("saved-store")).unwrap();
    cli(&["migrate"], false);
    assert!(cli(&["list"], true).is_empty());
}

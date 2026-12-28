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
 Hyprland) echo 'config ok';;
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
        ("info.json", r#"{"name":"Example"}"#),
        ("home/.config/hypr/hyprland.lua", "-- config"),
        ("home/.config/hypr/monitors.conf", "foreign"),
        ("home/.config/hypr/hyprlock.conf", "new"),
        ("home/.config/illogical-impulse/config.json", "{}"),
        ("home/.config/quickshell/ii/shell.qml", "// example"),
        (
            "home/.local/state/quickshell/user/generated/colors.json",
            "{}",
        ),
        ("icons/item", "icon"),
    ] {
        let path = profile.join(key);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, value).unwrap();
        manifest.insert(
            key.to_owned(),
            format!("{:x}", Sha256::digest(value)).into(),
        );
    }
    symlink("item", profile.join("icons/link")).unwrap();
    manifest.insert("icons/link".into(), "link item".into());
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
    cli(&["import-rice"], true);
    assert_eq!(cli(&["list"], true), "Example\n");
    cli(&["plan", "Example"], true);
    assert_eq!(fs::read(&lock).unwrap(), b"old");
    fs::write(home.join("locked"), "").unwrap();
    cli(&["use", "Example"], false);
    fs::remove_file(home.join("locked")).unwrap();
    fs::write(home.join("reject"), "").unwrap();
    cli(&["use", "Example"], false);
    assert_eq!(fs::read(&lock).unwrap(), b"old");
    assert!(!root.join("pending").exists());
    cli(&["use", "Example"], true);
    assert_eq!(fs::read(&lock).unwrap(), b"new");
    assert_eq!(fs::read(&monitor).unwrap(), b"local");
    cli(&["undo"], true);
    assert_eq!(fs::read(&lock).unwrap(), b"old");
    cli(&["favorite", "Example"], true);
    let catalog: serde_json::Value = serde_json::from_str(&cli(&["catalog"], true)).unwrap();
    assert_eq!(catalog["items"][0]["fav"], true);
    let data = home.join(".local/share/rice-manager");
    let index: serde_json::Value =
        serde_json::from_slice(&fs::read(data.join("collection.json")).unwrap()).unwrap();
    let path = data
        .join(index["generation"].as_str().unwrap())
        .join("profiles/Example");
    assert!(path.join("icons/link").is_symlink());
    fs::remove_file(profile.join("icons/link")).unwrap();
    symlink("../../../../outside", profile.join("icons/link")).unwrap();
    cli(&["import-rice"], false);
    assert_eq!(cli(&["list"], true), "Example\n");
    fs::write(path.join("icons/item"), "broken").unwrap();
    cli(&["use", "Example"], false);
}

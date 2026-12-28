use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::Path,
    process::Command,
};
use tempfile::tempdir;

fn run(root: &Path, args: &[&str], ok: bool) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_rice-manager"))
        .env_clear()
        .env("HOME", root)
        .env("PATH", root)
        .env("HYPRLAND_INSTANCE_SIGNATURE", "test")
        .args(args)
        .output()
        .unwrap();
    assert_eq!(
        out.status.success(),
        ok,
        "{args:?} {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn switch_between_disjoint_file_sets_and_undo() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let cfg = root.join(".config");
    fs::create_dir(&cfg).unwrap();
    for file in ["one", "two"] {
        fs::write(cfg.join(file), file).unwrap();
        run(root, &["save", file, "--wm", "generic", file], true);
    }
    fs::write(cfg.join("one"), "local").unwrap();
    fs::remove_file(cfg.join("two")).unwrap();
    run(root, &["plan", "one"], true);
    assert_eq!(fs::read(cfg.join("one")).unwrap(), b"local");
    run(root, &["use", "one"], true);
    run(root, &["use", "two"], true);
    assert_eq!(fs::read(cfg.join("one")).unwrap(), b"local");
    assert_eq!(fs::read(cfg.join("two")).unwrap(), b"two");
    run(root, &["undo"], true);
    assert!(!cfg.join("two").exists());
    assert_eq!(fs::read(cfg.join("one")).unwrap(), b"one");
    run(root, &["favorite", "one"], true);
    let catalog: serde_json::Value = serde_json::from_str(&run(root, &["catalog"], true)).unwrap();
    assert_eq!(catalog["current"], "one");
    assert_eq!(catalog["items"][0]["fav"], true);
}

#[test]
fn reject_paths_links_overwrite_and_corruption() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let cfg = root.join(".config");
    fs::create_dir(&cfg).unwrap();
    fs::write(cfg.join("file"), "ok").unwrap();
    symlink(root, cfg.join("link")).unwrap();
    for path in [
        "../file",
        "/tmp/file",
        "link/.config/file",
        "file/../file",
        "",
    ] {
        run(root, &["save", "test", "--wm", "generic", path], false);
    }
    run(
        root,
        &["save", "../escape", "--wm", "generic", "file"],
        false,
    );
    run(root, &["save", "test", "--wm", "generic", "file"], true);
    run(root, &["save", "test", "--wm", "generic", "file"], false);
    let obj = fs::read_dir(root.join(".local/share/rice-manager/objects"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::write(obj, "bad").unwrap();
    run(root, &["check", "test"], false);
    run(root, &["use", "test"], false);
    assert_eq!(fs::read(cfg.join("file")).unwrap(), b"ok");
}

#[test]
fn failed_reload_rolls_back_and_interrupted_reload_can_recover() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let cfg = root.join(".config");
    fs::create_dir(&cfg).unwrap();
    let target = cfg.join("hypr.conf");
    fs::write(&target, "broken").unwrap();
    run(
        root,
        &["save", "test", "--wm", "hyprland", "hypr.conf"],
        true,
    );
    fs::write(&target, "working").unwrap();
    let ctl = root.join("hyprctl");
    fs::write(&ctl, "#!/bin/sh\nexit 1\n").unwrap();
    fs::set_permissions(&ctl, fs::Permissions::from_mode(0o700)).unwrap();
    run(root, &["use", "test"], false);
    assert_eq!(fs::read(&target).unwrap(), b"working");
    run(root, &["use", "test"], false);
    fs::write(&ctl, "#!/bin/sh\nexit 0\n").unwrap();
    run(root, &["recover"], true);
    fs::write(
        &ctl,
        r#"#!/bin/sh
if [ "$1" = configerrors ]; then
    read -r line < "$HOME/.config/hypr.conf"
    if [ "$line" = broken ]; then echo "Invalid config"; fi
fi
exit 0
"#,
    )
    .unwrap();
    run(root, &["use", "test"], false);
    assert_eq!(fs::read(&target).unwrap(), b"working");
    assert!(!root.join(".local/share/rice-manager/pending.json").exists());
}

use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::Path,
    process::Command,
};

fn cli(home: &Path, args: &[&str], env: &[(&str, &str)], ok: bool) -> String {
    let r = Command::new(env!("CARGO_BIN_EXE_rice-manager"))
        .env_clear()
        .env("HOME", home)
        .env("PATH", home)
        .envs(env.iter().copied())
        .current_dir(home)
        .args(args)
        .output()
        .unwrap();
    assert_eq!(
        r.status.success(),
        ok,
        "{args:?}: {}",
        String::from_utf8_lossy(&r.stderr)
    );
    String::from_utf8(r.stdout).unwrap().trim().to_owned()
}

#[test]
fn round_trip_across_independent_homes() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let source = a.path();
    let dest = b.path();
    let key = "theme/colour scheme";
    fs::create_dir_all(source.join(".config/theme")).unwrap();
    fs::write(source.join(".config").join(key), b"dark").unwrap();
    fs::write(source.join("screenshot"), b"example").unwrap();
    cli(
        source,
        &[
            "save",
            "Demo",
            "--preview",
            "screenshot",
            "--require",
            "sample-tool",
            key,
        ],
        &[],
        true,
    );
    cli(source, &["export", "Demo", "bundle"], &[], true);
    cli(source, &["export", "Demo", "bundle"], &[], false);
    let path = source.join("bundle");
    let folder = path.to_str().unwrap();
    let info = cli(dest, &["inspect", folder], &[], true);
    assert!(info.contains("sample-tool") && info.contains(key));
    assert!(cli(dest, &["list"], &[], true).is_empty());
    cli(dest, &["import", folder, "--name", "New"], &[], true);
    cli(dest, &["import", folder, "--name", "New"], &[], false);
    cli(dest, &["check", "New"], &[], true);
    cli(dest, &["use", "New"], &[], false);
    assert!(!dest.join(".config").exists());
    let tool = dest.join("sample-tool");
    fs::write(&tool, "#!/bin/sh\nexit 1").unwrap();
    fs::set_permissions(&tool, fs::Permissions::from_mode(0o700)).unwrap();
    cli(dest, &["use", "New"], &[], true);
    let live = dest.join(".config").join(key);
    assert_eq!(fs::read(&live).unwrap(), b"dark");
    cli(dest, &["undo"], &[], true);
    assert!(!live.exists());
    cli(dest, &["export", "New", "copy"], &[], true);
    assert_eq!(fs::read(dest.join("copy/preview")).unwrap(), b"example");
}

#[test]
fn reject_tampering_links_unknown_fields_and_escape() {
    let temp = tempfile::tempdir().unwrap();
    let h = temp.path();
    fs::create_dir(h.join(".config")).unwrap();
    fs::write(h.join(".config/file"), "text").unwrap();
    cli(h, &["save", "Safe", "file"], &[], true);
    cli(h, &["export", "Safe", "bundle"], &[], true);
    let manifest = h.join("bundle/rice.toml");
    let original = fs::read_to_string(&manifest).unwrap();
    for modified in [
        original.replace("\"file\"", "\"../file\""),
        original.replace("\"file\"", "\"/etc/config\""),
        original.replace("\"file\"", "\"hypr/monitors.conf\""),
        original.replace("version = 1", "version = 99"),
        format!("hook = \"bad\"\n{original}"),
    ] {
        assert_ne!(modified, original);
        fs::write(&manifest, modified).unwrap();
        cli(h, &["import", "bundle", "--name", "Unsafe"], &[], false);
    }
    fs::write(manifest, original).unwrap();
    let data = h.join("bundle/config/file");
    fs::write(&data, "altered").unwrap();
    cli(h, &["inspect", "bundle"], &[], false);
    fs::remove_file(&data).unwrap();
    symlink(h.join(".config/file"), data).unwrap();
    cli(h, &["import", "bundle", "--name", "Unsafe"], &[], false);
    assert_eq!(cli(h, &["list"], &[], true), "Safe");
}

#[test]
fn detect_sessions_and_safe_fallback() {
    let t = tempfile::tempdir().unwrap();
    let h = t.path();
    for (key, value, expected) in [
        ("HYPRLAND_INSTANCE_SIGNATURE", "example", "hyprland"),
        ("SWAYSOCK", "example", "sway"),
        ("NIRI_SOCKET", "example", "niri"),
        ("XDG_CURRENT_DESKTOP", "BSPWM", "bspwm"),
        ("XDG_CURRENT_DESKTOP", "awesome", "awesome"),
        ("XDG_CURRENT_DESKTOP", "unknown", "generic"),
    ] {
        assert_eq!(cli(h, &["detect"], &[(key, value)], true), expected);
    }
    assert_eq!(
        cli(
            h,
            &["detect"],
            &[("NIRI_SOCKET", "one"), ("SWAYSOCK", "two")],
            true
        ),
        "generic"
    );
    for wm in ["i3", "qtile"] {
        assert_eq!(
            cli(
                h,
                &["detect"],
                &[("XDG_CURRENT_DESKTOP", wm), ("DISPLAY", ":88")],
                true
            ),
            wm
        );
    }
}

#[test]
fn new_adapters_use_fixed_commands() {
    let t = tempfile::tempdir().unwrap();
    let h = t.path();
    fs::create_dir(h.join(".config")).unwrap();
    fs::write(h.join(".config/file"), "value").unwrap();
    for (wm, expected) in [
        ("qtile", "cmd-obj -o cmd -f reload_config"),
        ("niri", "validate"),
    ] {
        let env = [
            ("XDG_CURRENT_DESKTOP", wm),
            ("WAYLAND_DISPLAY", "test"),
            ("NIRI_SOCKET", if wm == "niri" { "test" } else { "" }),
        ];
        let tool = h.join(wm);
        fs::write(&tool, "#!/bin/sh\necho \"$*\" > \"$HOME/result\"\n").unwrap();
        fs::set_permissions(tool, fs::Permissions::from_mode(0o700)).unwrap();
        cli(h, &["save", wm, "file"], &env, true);
        cli(h, &["use", wm], &env, true);
        assert_eq!(
            fs::read_to_string(h.join("result")).unwrap().trim(),
            expected
        );
        cli(h, &["reset"], &env, true);
    }
}

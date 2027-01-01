use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::PathBuf,
    process::Command,
};

struct Home(tempfile::TempDir);
impl Home {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }
    fn path(&self, k: &str) -> PathBuf {
        self.0.path().join(k)
    }
    fn store(&self, k: &str) -> PathBuf {
        self.path(".local/share/rice-manager").join(k)
    }
    fn cfg(&self, k: &str) -> PathBuf {
        self.path(".config").join(k)
    }
    fn file(&self, k: &str, v: &str) {
        let p = self.cfg(k);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, v).unwrap();
    }
    fn stub(&self, cmd: &str, body: &str) {
        let p = self.path(cmd);
        fs::write(
            &p,
            format!("#!/bin/sh\necho \"{cmd} $*\" >> \"$HOME/log\"\n{body}\n"),
        )
        .unwrap();
        fs::set_permissions(p, fs::Permissions::from_mode(0o700)).unwrap();
    }
    fn run(&self, args: &[&str], env: &[(&str, &str)], ok: bool) -> String {
        let r = Command::new(env!("CARGO_BIN_EXE_rice-manager"))
            .env_clear()
            .env("HOME", self.0.path())
            .env("PATH", self.0.path())
            .envs(env.iter().copied())
            .current_dir(self.0.path())
            .args(args)
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&r.stderr);
        assert_eq!(
            r.status.success(),
            ok,
            "{args:?} {err} {}",
            String::from_utf8_lossy(&r.stdout)
        );
        if ok {
            String::from_utf8(r.stdout).unwrap().trim().to_owned()
        } else {
            err.into_owned()
        }
    }
    fn ok(&self, args: &[&str]) -> String {
        self.run(args, &[], true)
    }
    fn fail(&self, args: &[&str]) -> String {
        self.run(args, &[], false)
    }
    fn json(&self, args: &[&str]) -> Value {
        serde_json::from_str(&self.ok(args)).unwrap()
    }
    fn read(&self, k: &str) -> String {
        fs::read_to_string(self.cfg(k)).unwrap()
    }
    fn pair(&self) {
        for name in ["A", "B"] {
            self.file("theme", name);
            self.ok(&["save", name, "theme"]);
        }
        self.file("theme", "baseline");
        self.ok(&["use", "A"]);
    }
}

#[test]
fn dirty_content_mode_and_absence_survive_force_gc_and_restore() {
    let h = Home::new();
    h.pair();
    h.file("theme", "user edit");
    for args in [
        &["use", "B"][..],
        &["undo"],
        &["reset"],
        &["next"],
        &["prev"],
    ] {
        assert!(h.fail(args).contains("theme"));
        assert_eq!(h.read("theme"), "user edit");
    }
    assert_eq!(h.json(&["plan", "B", "--json"])["dirty"], json!(["theme"]));
    assert!(h.ok(&["diff", "--text"]).contains("+user edit"));
    h.ok(&["use", "B", "--force"]);
    let rescue = h.ok(&["backups"]);
    assert!(rescue.starts_with("rescue-"));
    h.ok(&["undo"]);
    assert_eq!(h.read("theme"), "user edit");
    h.ok(&["update"]);
    assert_eq!(h.json(&["diff", "--json"])["files"], json!([]));
    fs::set_permissions(h.cfg("theme"), fs::Permissions::from_mode(0o755)).unwrap();
    assert!(h.fail(&["reset"]).contains("theme"));
    assert_eq!(
        h.json(&["diff", "--json"])["files"][0]["status"],
        "mode changed"
    );
    fs::remove_file(h.cfg("theme")).unwrap();
    assert!(h.fail(&["undo"]).contains("theme"));
    h.ok(&["use", "B", "--force"]);
    h.ok(&["reset"]);
    h.ok(&["gc", "--prune"]);
    h.ok(&["restore", &rescue]);
    assert_eq!(h.read("theme"), "user edit");
}

#[test]
fn undo_protects_files_no_longer_in_the_active_profile() {
    let h = Home::new();
    h.pair();
    h.file("other", "ok");
    h.ok(&["save", "C", "other"]);
    h.ok(&["use", "C"]);
    h.file("theme", "post-switch");
    assert!(h.fail(&["undo"]).contains("theme"));
    assert_eq!(h.read("theme"), "post-switch");
    h.ok(&["undo", "--force"]);
    assert_eq!(h.read("theme"), "A");
}

#[test]
fn wm_bound_through_generic_and_state_upgrade() {
    let h = Home::new();
    h.file("sway/config", "example");
    h.stub("swaymsg", r#"echo '[{"success":true}]'"#);
    h.stub("hyprctl", "exit 0");
    let env = [
        ("SWAYSOCK", "fake"),
        ("HYPRLAND_INSTANCE_SIGNATURE", "fake"),
    ];
    for wm in ["sway", "generic", "hyprland"] {
        h.ok(&["save", wm, "--wm", wm, "sway/config"]);
    }
    h.run(&["use", "sway"], &env, true);
    let path = h.store("state.json");
    let mut state: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    state["active"]
        .as_object_mut()
        .unwrap()
        .remove("session_wm");
    state.as_object_mut().unwrap().remove("expected");
    fs::write(&path, state.to_string()).unwrap();
    h.run(&["use", "generic"], &env, true);
    assert!(h.run(&["use", "hyprland"], &env, false).contains("reset"));
    h.run(&["reset"], &env, true);
    assert_eq!(
        fs::read_to_string(h.path("log"))
            .unwrap()
            .matches("swaymsg reload")
            .count(),
        3
    );
    h.run(&["use", "hyprland"], &env, true);
}

#[test]
fn recovery_without_ipc_and_preverification_of_all_objects() {
    let h = Home::new();
    h.stub("swaymsg", "exit 1");
    for k in ["a", "z"] {
        h.file(k, "applied");
    }
    h.ok(&["save", "S", "--wm", "sway", "a", "z"]);
    for k in ["a", "z"] {
        h.file(k, k);
    }
    h.run(&["use", "S"], &[("SWAYSOCK", "fake")], false);
    assert!(h.fail(&["recover"]).contains("--files-only"));
    let journal = h.store("pending.json");
    let data: Value = serde_json::from_slice(&fs::read(&journal).unwrap()).unwrap();
    let z = h
        .store("objects")
        .join(data["rollback"]["files"]["z"]["hash"].as_str().unwrap());
    fs::write(&z, "damage").unwrap();
    h.file("a", "interrupted");
    h.fail(&["recover", "--files-only"]);
    assert_eq!(h.read("a"), "interrupted");
    assert!(journal.exists());
    fs::write(&z, "z").unwrap();
    h.ok(&["recover", "--files-only"]);
    assert!(!journal.exists());
    assert_eq!(h.read("a"), "a");
    h.ok(&["plan", "S"]);
}

#[test]
fn preverify_reset_and_undo_before_live_writes() {
    let h = Home::new();
    h.file("a", "dark");
    h.file("z", "dark");
    h.ok(&["save", "D", "a", "z"]);
    h.file("a", "light");
    h.file("z", "special");
    h.ok(&["use", "D"]);
    let state: Value = serde_json::from_slice(&fs::read(h.store("state.json")).unwrap()).unwrap();
    let hash = state["active"]["originals"]["z"]["hash"].as_str().unwrap();
    fs::write(h.store("objects").join(hash), "damaged").unwrap();
    for op in ["undo", "reset"] {
        h.fail(&[op]);
        assert_eq!(h.read("a"), "dark");
        assert!(!h.store("pending.json").exists());
    }
}

#[test]
fn metadata_names_backups_favorites_and_gc() {
    let h = Home::new();
    h.pair();
    h.ok(&["favorite", "A"]);
    h.ok(&["backup", "keep"]);
    h.ok(&["rename", "A", "Active"]);
    assert_eq!(h.json(&["catalog"])["current"], "Active");
    h.ok(&["use", "B"]);
    h.ok(&["rename", "Active", "Previous"]);
    h.ok(&["undo"]);
    let c = h.json(&["catalog"]);
    assert_eq!(c["current"], "Previous");
    assert_eq!(c["items"][1]["fav"], true);
    h.fail(&["delete", "Previous"]);
    h.ok(&["reset"]);
    h.ok(&["delete", "Previous"]);
    assert_eq!(h.json(&["list", "--json"]), json!(["B"]));
    h.ok(&["gc", "--prune"]);
    h.ok(&["restore", "keep"]);
    assert_eq!(h.read("theme"), "A");
    h.ok(&["forget-backup", "keep"]);
    let orphan = "f".repeat(64);
    fs::write(h.store("objects").join(&orphan), b"garbage").unwrap();
    assert!(h.ok(&["gc", "--dry-run"]).contains(&orphan));
    assert!(h.store("objects").join(&orphan).exists());
    h.ok(&["gc", "--prune"]);
    assert!(!h.store("objects").join(&orphan).exists());
    h.fail(&["rename", "B", "../escape"]);
}

#[test]
fn directories_exclusions_extra_files_and_symlinks() {
    let h = Home::new();
    for k in [
        "hypr/monitors.conf",
        "hypr/hypridle.conf",
        "hypr/hyprland.conf",
        "hypr/local/skip",
        "app/c",
    ] {
        h.file(k, k);
    }
    h.ok(&[
        "save",
        "Desktop",
        "hypr/",
        "app",
        "--exclude",
        "hypr/local/",
    ]);
    assert_eq!(
        h.json(&["plan", "Desktop", "--json"])["files"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    h.ok(&["use", "Desktop"]);
    h.file("app/b", "new");
    fs::remove_file(h.cfg("app/c")).unwrap();
    let diff = h.json(&["diff", "--json"]);
    assert_eq!(diff["files"][0]["status"], "extra");
    assert_eq!(diff["files"][1]["status"], "missing");
    h.ok(&["update"]);
    h.ok(&["reset"]);
    assert_eq!(h.read("app/b"), "new");
    assert_eq!(h.read("hypr/monitors.conf"), "hypr/monitors.conf");
    symlink(h.path("outside"), h.cfg("hypr/link")).unwrap();
    h.fail(&["save", "Unsafe", "hypr/"]);
}

#[test]
fn reports_are_read_only_and_toml_review_binds_the_import() {
    let h = Home::new();
    let d = Home::new();
    h.file("app/secret.lua", "exec-once = /home/alice/sample");
    h.ok(&["save", "Rice", "app/"]);
    h.ok(&["export", "Rice", "bundle"]);
    let m = h.path("bundle/rice.toml");
    let text = fs::read_to_string(&m)
        .unwrap()
        .replace("version = 1", "version = 1 # inline")
        .replace("\"Rice\"", "'Rice'")
        .replace("requires = []", "requires = [\n  'fuzzel', # hello\n]");
    fs::write(&m, &text).unwrap();
    let dir = h.path("bundle");
    let folder = dir.to_str().unwrap();
    let report = d.json(&["inspect", folder, "--json"]);
    let warnings = report["files"][0]["warnings"].as_array().unwrap();
    for flag in [
        "execution directive",
        "possible private file",
        "personal home path",
        "script or application code",
        "file type or path not assessed",
    ] {
        assert!(
            warnings.contains(&json!(flag)),
            "missing {flag}: {warnings:?}"
        );
    }
    for cmd in ["catalog", "doctor", "list", "gc"] {
        d.json(&[cmd, "--json"]);
    }
    assert!(!d.store("").exists());
    let id = report["id"].as_str().unwrap();
    fs::write(&m, text.replace("'Rice'", "'Other'")).unwrap();
    d.fail(&["import", folder, "--reviewed", id]);
    fs::write(&m, text).unwrap();
    d.ok(&["import", folder, "--reviewed", id]);
    assert_eq!(d.ok(&["list"]), "Rice");
    assert!(!d.cfg("app").exists());
}

#[test]
fn fixed_app_reload_capture_and_palette() {
    let h = Home::new();
    h.stub("makoctl", "exit 1");
    h.stub("loginctl", "echo no");
    h.stub("grim", r#"printf '\211PNG\r\n\032\nimage' > "$1""#);
    h.file("kitty/theme", "hello");
    h.file("kitty/colors.json",r##"{"surface":"#111111","on_surface":"#eeeeee","primary":"#999999","secondary":"#abcdef","tertiary":"#123456","error":"#ff1111"}"##);
    h.ok(&["save", "P", "--reload", "mako", "kitty/"]);
    h.fail(&["save", "Bad", "--reload", "run-script", "kitty/"]);
    h.ok(&["use", "P"]);
    assert_eq!(h.json(&["catalog"])["items"][0]["palette"][0], "#111111");
    h.run(&["capture"], &[("WAYLAND_DISPLAY", "test")], true);
    assert!(h.json(&["catalog"])["items"][0]["photo"].is_string());
    h.ok(&["clear-preview"]);
    assert!(h.json(&["catalog"])["items"][0]["photo"].is_null());
    assert!(
        fs::read_to_string(h.path("log"))
            .unwrap()
            .contains("makoctl reload")
    );
}

#[test]
fn hyprpaper_uses_the_current_ipc_request() {
    let h = Home::new();
    // hyprctl accepts only these requests since hyprpaper 0.8.
    h.stub(
        "hyprctl",
        r#"case "$1 $2" in
  "hyprpaper wallpaper"|"hyprpaper listactive") ;;
  *) echo "error: invalid hyprpaper request"; exit 1;;
esac"#,
    );
    h.file("theme", "wall");
    let image = h.path("wall.png");
    fs::write(&image, "image").unwrap();
    h.ok(&[
        "save",
        "Wall",
        "--wm",
        "generic",
        "--wallpaper",
        image.to_str().unwrap(),
        "--backend",
        "hyprpaper",
        "theme",
    ]);
    h.ok(&["use", "Wall"]);
    let log = fs::read_to_string(h.path("log")).unwrap();
    let request = log
        .lines()
        .find_map(|l| l.strip_prefix("hyprctl hyprpaper wallpaper ,"))
        .unwrap_or_else(|| panic!("Unexpected request: {log}"));
    let (path, fit) = request.rsplit_once(',').unwrap();
    assert_eq!(fs::read(path).unwrap(), b"image");
    assert_eq!(fit, "cover");
}

#[test]
fn schedule_uses_real_binary_and_renames_references() {
    let h = Home::new();
    h.pair();
    h.stub("systemctl", "exit 0");
    h.stub(
        "loginctl",
        r#"case "$*" in *Display*) echo 42;; *Active*) echo yes;; *LockedHint*) echo no;; esac"#,
    );
    h.ok(&["schedule", "--day", "A", "--night", "B"]);
    assert!(
        h.read("systemd/user/rice-day-night.service")
            .contains(env!("CARGO_BIN_EXE_rice-manager"))
    );
    h.ok(&["rename", "B", "Night"]);
    assert_eq!(h.json(&["schedule"])["night"], "Night");
    h.ok(&["tick"]);
    h.fail(&["delete", "Night"]);
    h.ok(&["schedule-off"]);
    assert!(!h.cfg("systemd/user/rice-day-night.timer").exists());
}

#[test]
fn stale_switch_and_export_reviews_are_rejected() {
    let h = Home::new();
    h.pair();
    let plan = h.json(&["plan", "B", "--json"]);
    let id = plan["id"].as_str().unwrap();
    h.file("theme", "after review");
    assert!(
        h.fail(&["use", "B", "--force", "--reviewed", id])
            .contains("since review")
    );
    assert_eq!(h.read("theme"), "after review");
    let r = h.json(&["export", "A", "share", "--dry-run", "--json"]);
    let id = r["id"].as_str().unwrap();
    h.ok(&["update", "A"]);
    h.fail(&["export", "A", "share", "--reviewed", id]);
    assert!(!h.path("share").exists());
    let id = h.json(&["plan", "B", "--json"]);
    h.ok(&["use", "B", "--reviewed", id["id"].as_str().unwrap()]);
    assert_eq!(h.read("theme"), "B");
}
#[test]
fn interrupted_metadata_batch_replays_before_writing() {
    let h = Home::new();
    h.pair();
    fs::write(h.store("maintenance.json"), r#"{"favorites.json":["A"]}"#).unwrap();
    h.fail(&["list"]);
    h.ok(&["recover"]);
    assert_eq!(h.json(&["catalog"])["items"][0]["fav"], true);
    assert!(!h.store("maintenance.json").exists());
}

#[test]
fn validate_niri_candidate_before_writing() {
    let h = Home::new();
    h.file("niri/config.kdl", "bad");
    h.stub(
        "niri",
        "test \"$1\" = validate && test \"$2\" = -c && exit 1\nexit 0",
    );
    h.ok(&["save", "Bad", "--wm", "niri", "niri/"]);
    h.file("niri/config.kdl", "good");
    h.run(&["use", "Bad"], &[("NIRI_SOCKET", "test")], false);
    assert_eq!(h.read("niri/config.kdl"), "good");
    assert!(!h.store("pending.json").exists());
}

#[path = "cases/review.rs"]
mod review;

#[path = "cases/overlays.rs"]
mod overlays;

#[path = "cases/schedule.rs"]
mod scheduled;

#[path = "cases/model.rs"]
mod model;

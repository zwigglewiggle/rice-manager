use sha2::{Digest, Sha256};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    process::Command,
};

#[test]
fn import_is_opt_in_atomic_and_uses_verified_snapshot() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let root = home.join(".local/share/rice");
    let profile = root.join("profiles/Example");
    fs::create_dir_all(profile.join("icons")).unwrap();
    let info = r#"{"name":"Example"}"#;
    fs::write(profile.join("info.json"), info).unwrap();
    fs::write(profile.join("icons/item"), "icon").unwrap();
    symlink("item", profile.join("icons/link")).unwrap();
    let manifest = serde_json::json!({
        "info.json":format!("{:x}",Sha256::digest(info)),
        "icons/item":format!("{:x}",Sha256::digest("icon")),
        "icons/link":"link item"
    });
    fs::write(profile.join("hashes.json"), manifest.to_string()).unwrap();
    let helper = home.join(".local/bin/rice");
    fs::create_dir_all(helper.parent().unwrap()).unwrap();
    fs::write(
        &helper,
        r#"#!/usr/bin/env python3
from pathlib import Path
import sys
BASE=Path.home()/'.local/share/rice'
def profile(n): return BASE/'profiles'/n
def use(p): (BASE/'applied').write_text(str(p))
if __name__=='__main__':
    if sys.argv[1]=='catalog':
        print('{"items":[{"name":"Example","missing":[]}],"current":"Example","undo":false}')
    elif sys.argv[1]!='check':
        sys.exit(1)
"#,
    )
    .unwrap();
    fs::set_permissions(&helper, fs::Permissions::from_mode(0o700)).unwrap();
    let cli = |args: &[&str], ok: bool| {
        let result = Command::new(env!("CARGO_BIN_EXE_rice-manager"))
            .env_clear()
            .env("HOME", home)
            .env("PATH", "/usr/bin:/bin")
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
    assert!(!root.join("applied").exists());
    cli(&["use", "Example"], true);
    let path = std::path::PathBuf::from(fs::read_to_string(root.join("applied")).unwrap());
    assert!(path.starts_with(home.join(".local/share/rice-manager")));
    assert!(path.join("icons/link").is_symlink());
    fs::remove_file(profile.join("icons/link")).unwrap();
    symlink("../../../../outside", profile.join("icons/link")).unwrap();
    cli(&["import-rice"], false);
    assert_eq!(cli(&["list"], true), "Example\n");
    fs::write(path.join("icons/item"), "broken").unwrap();
    cli(&["use", "Example"], false);
    fs::write(helper, "#!/bin/sh\nexit 0\n").unwrap();
    cli(&["legacy", "doctor"], false);
}

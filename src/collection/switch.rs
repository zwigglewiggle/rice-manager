use super::{
    copy, home, inventory,
    session::{self, Info, LIVE, Stack, info, wallpaper},
    source, verify,
};
use crate::store::{digest, read, write};
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

pub const LUA: &str = ".config/hypr/hyprland.lua";
pub const CONF: &str = ".config/illogical-impulse/config.json";
pub const GEN: &str = ".local/state/quickshell/user/generated";

pub fn managed(stack: &Stack) -> Vec<(String, bool)> {
    let mut dirs:Vec<String>="hypr matugen Kvantum kitty foot fuzzel fontconfig kde-material-you-colors wlogout cava zshrc.d".split_whitespace().map(|n|format!(".config/{n}")).collect();
    dirs.extend([GEN.into(), ".local/share/konsole".into()]);
    let mut files:Vec<String>="gtk-3.0/gtk.css gtk-4.0/gtk.css gtk-3.0/settings.ini gtk-4.0/settings.ini gtkrc gtkrc-2.0 kdeglobals darklyrc konsolerc starship.toml fish/config.fish".split_whitespace().map(|n|format!(".config/{n}")).collect();
    for v in ["Dark", "Light"] {
        for suffix in ["", "2", "_darker_titlebar", "_darker_titlebar2"] {
            files.push(format!(
                ".local/share/color-schemes/MaterialYou{v}{suffix}.colors"
            ));
        }
    }
    if stack.ii() {
        dirs.extend([
            ".config/quickshell/ii".into(),
            ".config/illogical-impulse/actions".into(),
        ]);
        files.push(CONF.into());
    } else {
        dirs.push(LIVE.into());
    }
    dirs.into_iter()
        .map(|d| (d, true))
        .chain(files.into_iter().map(|f| (f, false)))
        .collect()
}

fn target(root: &Path, rel: &str, dir: bool) -> Result<PathBuf> {
    let mut path = root.to_owned();
    for part in rel.split('/') {
        path.push(part);
        ensure!(
            !path.is_symlink(),
            "Refusing linked target {}",
            path.display()
        );
    }
    ensure!(
        !path.try_exists()? || if dir { path.is_dir() } else { path.is_file() },
        "Invalid target {}",
        path.display()
    );
    Ok(path)
}

pub fn seal(dir: &Path) -> Result<()> {
    let mut entries = BTreeMap::new();
    inventory(dir, dir, &mut entries)?;
    write(&dir.join("hashes.json"), &entries)
}

pub fn validate(dir: &Path) -> Result<Info> {
    let i = info(dir)?;
    let root = dir.join("home");
    i.stack.validate_assets(&root)?;
    if i.stack.ii() {
        let _: serde_json::Value = read(&root.join(CONF))?;
        let _: serde_json::Value = read(&root.join(GEN).join("colors.json"))?;
        if !i.wallpaper.is_empty() {
            wallpaper(dir)?;
        }
    } else {
        ensure!(
            fs::read_to_string(root.join(LUA))?.contains("rice start"),
            "Missing modular autostart"
        );
    }
    let tmp = tempfile::tempdir()?;
    let cfg = tmp.path().join(".config");
    fs::create_dir(&cfg)?;
    copy(&root.join(".config/hypr"), &cfg.join("hypr"))?;
    let result = Command::new("timeout")
        .args(["35", "Hyprland", "--verify-config", "-c"])
        .arg(tmp.path().join(LUA))
        .env("HOME", tmp.path())
        .env("XDG_CONFIG_HOME", &cfg)
        .env("XDG_RUNTIME_DIR", tmp.path())
        .env("XDG_CACHE_HOME", tmp.path().join(".cache"))
        .output()?;
    let log = format!(
        "{} {}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    ensure!(
        result.status.success() && log.to_lowercase().contains("config ok"),
        "Hyprland validation failed: {log}"
    );
    Ok(i)
}

pub fn inherit_vim(dir: &Path, base: &Path, explicit: Option<&Path>) -> Result<()> {
    if let Some(file) = explicit {
        fs::copy(file, dir.join("vim.vim"))?;
    } else {
        for name in [
            "vim.vim",
            "home/.vimrc",
            "home/.vim/vimrc",
            "home/.config/vim/vimrc",
        ] {
            let src = base.join(name);
            if src.is_file() {
                fs::copy(src, dir.join("vim.vim"))?;
                break;
            }
        }
    }
    Ok(())
}

pub fn snapshot(
    dir: &Path,
    name: &str,
    stack: &Stack,
    base: &Path,
    explicit: Option<&Path>,
) -> Result<()> {
    let root = dir.join("home");
    fs::create_dir_all(&root)?;
    let live = home()?;
    for (rel, is_dir) in managed(stack) {
        let src = target(&live, &rel, is_dir)?;
        if !src.try_exists()? {
            continue;
        }
        let dst = root.join(&rel);
        fs::create_dir_all(dst.parent().unwrap())?;
        copy(&src, &dst)?;
    }
    let mut wall = String::new();
    if stack.ii() {
        let data: serde_json::Value = read(&root.join(CONF))?;
        if let Some(path) = data["background"]["wallpaperPath"]
            .as_str()
            .filter(|s| !s.is_empty())
        {
            wall = path.into();
            let mut src = PathBuf::from(path);
            if !src.is_file() {
                ensure!(info(base)?.wallpaper == wall, "Wallpaper unavailable");
                src = wallpaper(base)?;
            }
            fs::copy(
                &src,
                dir.join("wallpaper")
                    .with_extension(src.extension().context("Wallpaper extension missing")?),
            )?;
        }
    }
    inherit_vim(dir, base, explicit)?;
    write(
        &dir.join("info.json"),
        &Info {
            name: name.into(),
            stack: stack.clone(),
            wallpaper: wall,
        },
    )?;
    seal(dir)?;
    validate(dir)?;
    Ok(())
}

fn sync(dir: &Path, i: &Info) -> Result<()> {
    let root = dir.join("home");
    let live = home()?;
    let mut entries = managed(&i.stack);
    if dir.join("from.json").is_file() {
        let from: Stack = read(&dir.join("from.json"))?;
        for entry in managed(&from) {
            if !entries.contains(&entry) && root.join(&entry.0).try_exists()? {
                entries.push(entry);
            }
        }
    }
    for (rel, d) in &entries {
        target(&live, rel, *d)?;
        target(&root, rel, *d)?;
    }
    for (rel, is_dir) in entries {
        let src = root.join(&rel);
        let dst = live.join(&rel);
        if !src.try_exists()? {
            if !is_dir && dst.is_file() {
                fs::remove_file(dst)?;
            }
            continue;
        }
        fs::create_dir_all(dst.parent().unwrap())?;
        let mut c = Command::new("timeout");
        c.args(["60", "rsync", "-ac", "--delay-updates"]);
        if is_dir {
            c.args(["--delete-delay", "--safe-links"]);
            if rel == ".config/hypr" {
                c.args([
                    "--exclude=/monitors.conf",
                    "--exclude=/workspaces.conf",
                    "--exclude=/hypridle.conf",
                ]);
            }
            c.arg(src.join("")).arg(dst.join(""));
        } else {
            c.arg(src).arg(dst);
        }
        ensure!(c.status()?.success(), "Could not synchronize {rel}");
    }
    if !i.wallpaper.is_empty() {
        let stored = wallpaper(dir)?;
        let data = fs::read(&stored)?;
        let hash = digest(&data);
        if !fs::read(&i.wallpaper).is_ok_and(|b| digest(&b) == hash) {
            let backup = source()?
                .join("wallpapers")
                .join(hash)
                .with_extension(stored.extension().context("Missing wallpaper extension")?);
            crate::store::atomic(&backup, &data, 0o600)?;
            let mut config: serde_json::Value = read(&live.join(CONF))?;
            config["background"]["wallpaperPath"] = serde_json::json!(backup);
            write(&live.join(CONF), &config)?;
            crate::store::atomic(
                &live.join(GEN).join("wallpaper/path.txt"),
                format!("{}\n", backup.display()).as_bytes(),
                0o600,
            )?;
        }
    }
    Ok(())
}

fn apply(dir: &Path, i: &Info, old: &Stack) -> Result<()> {
    session::stop(old, &i.stack)?;
    sync(dir, i)?;
    session::reload(&i.stack)?;
    write(&source()?.join("current.json"), &i.name)
}

pub fn switch(dir: &Path) -> Result<()> {
    let base = source()?;
    let pending = base.join("pending");
    ensure!(!pending.try_exists()?, "Run rice-manager recover first");
    let new = validate(dir)?;
    let active = session::active()?;
    session::preflight(&active, &new.stack)?;
    let old = session::current()?;
    let tmp = tempfile::tempdir_in(&base)?;
    let before = tmp.path().join("before");
    snapshot(
        &before,
        &old,
        &active,
        &base.join("profiles").join(&old),
        None,
    )?;
    // Back up dormant shell files that the destination will replace too.
    let live = home()?;
    for (rel, is_dir) in managed(&new.stack) {
        let src = target(&live, &rel, is_dir)?;
        let dst = before.join("home").join(&rel);
        if src.try_exists()? && !dst.try_exists()? {
            fs::create_dir_all(dst.parent().unwrap())?;
            copy(&src, &dst)?;
        }
    }
    let restore = info(&before)?;
    write(&before.join("from.json"), &new.stack)?;
    seal(&before)?;
    session::unlocked()?;
    fs::rename(before, &pending)?;
    if let Err(e) = apply(dir, &new, &active) {
        apply(&pending, &restore, &new.stack)
            .with_context(|| format!("{e:#}. Rollback failed. Run rice-manager recover"))?;
        fs::rename(pending, tmp.path().join("rolled-back"))?;
        return Err(e.context("Profile switch rolled back"));
    }
    let undo = base.join("undo");
    if undo.try_exists()? {
        fs::rename(&undo, tmp.path().join("previous"))?;
    }
    fs::rename(pending, undo)?;
    Ok(())
}

pub fn restore(recover: bool) -> Result<()> {
    let base = source()?;
    let p = base.join(if recover { "pending" } else { "undo" });
    let i = info(&p)?;
    ensure!(
        !i.name.starts_with('.') && !i.name.contains('/'),
        "Invalid snapshot name"
    );
    verify(&p, &i.name)?;
    if !recover {
        return switch(&p);
    }
    validate(&p)?;
    i.stack.require()?;
    session::unlocked()?;
    let old = if p.join("from.json").is_file() {
        read(&p.join("from.json"))?
    } else if session::qs_alive() {
        Stack::default()
    } else {
        Stack {
            shell: "modular".into(),
            ..Stack::default()
        }
    };
    apply(&p, &i, &old)?;
    let archive = tempfile::tempdir_in(&base)?.keep();
    fs::rename(p, archive.join("recovered"))?;
    Ok(())
}

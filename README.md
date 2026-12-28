# Rice Manager

Save a named set of Linux desktop configuration files, compare profiles in a Qt
gallery and switch between them from the command line. The Rust CLI runs
independently of Qt. This is an early development version for trusted local
configurations.

| Session | Reload action | Requirements |
| --- | --- | --- |
| Hyprland | hyprctl reload and configerrors | hyprctl, running Hyprland |
| Sway | swaymsg reload | swaymsg, SWAYSOCK |
| i3 | i3-msg reload | i3-msg, i3 session on X11 |
| Generic | File changes only | Applications must reread their files |

Use a profile within its desktop session. Run `rice-manager reset` before
leaving the session to manage a different window manager. This tool does not
start a new compositor or restart bars, launchers or lock services.

## Build on Arch Linux

```sh
sudo pacman -S --needed base-devel rust cmake qt6-base
cargo build --locked --release
install -Dm755 target/release/rice-manager ~/.local/bin/rice-manager
cmake -S . -B build -DCMAKE_BUILD_TYPE=Release
cmake --build build
cmake --install build --prefix "$HOME/.local"
```

For CLI-only use, skip Qt and CMake. Put ~/.local/bin on your PATH.
The gallery runs the rice-manager executable in the same directory.

## Try it in an isolated directory

```sh
(
  sandbox=$(mktemp -d)
  export XDG_CONFIG_HOME="$sandbox/config" XDG_DATA_HOME="$sandbox/data"
  mkdir -p "$XDG_CONFIG_HOME/example"
  echo dark > "$XDG_CONFIG_HOME/example/theme"
  rice-manager save Dark --wm generic example/theme
  echo light > "$XDG_CONFIG_HOME/example/theme"
  rice-manager save Light --wm generic example/theme
  rice-manager plan Dark
  rice-manager use Dark
  cat "$XDG_CONFIG_HOME/example/theme"
  rice-manager undo
  cat "$XDG_CONFIG_HOME/example/theme"
)
```

## Manage your desktop

Back up your configurations independently before trying the alpha. Use a fresh
profile name for each snapshot. Select individual regular files inside
XDG_CONFIG_HOME (default ~/.config). Include each profile's own lock screen
and theme files if desired.

```sh
rice-manager save Work --wm sway sway/config waybar/style.css
rice-manager check Work
rice-manager plan Work
rice-manager menu Work
```

Use `--preview /path/to/screenshot.png` with save for an actual preview.
Without a screenshot the gallery shows a generic illustration.
The current gallery uses German labels. Use `rice-manager --help` for CLI commands.

## Storage and recovery

Data lives under XDG_DATA_HOME/rice-manager (default ~/.local/share/rice-manager).
Each version 1 profile records its desktop, relative paths, modes and SHA-256
object identifiers in JSON. The store is private to the user. Files and
screenshots can contain sensitive data. Never publish your store. Checksums
detect damage but cannot establish who wrote a profile.

- The manager rejects symlinks, parent traversal and absolute target paths.
- Applying a profile replaces whole files. Files unique to the previous
  profile return to their pre-switch contents. Changes made while a profile
  was active can be overwritten. Save them under a new name first.
- Each file is replaced atomically. Multiple files can be visible at different
  stages during a switch. Avoid concurrent editors or other dotfile managers.
- A failed reload triggers rollback. If interrupted, inspect the files and
  run `rice-manager recover` from the same session. Undo retains one switch.
  Old objects remain locally, even after undo.
- File modes are preserved. Ownership, ACLs, extended attributes and hard links
  are outside this version's scope.

## Optional migration from the earlier Hyprland manager

Skip this section for a fresh installation. The regular file-based CLI and
gallery work without the original manager. For existing installations,
`rice-manager import-rice` **executes the trusted local ~/.local/bin/rice
program** and checks its profiles. Do this only if you recognize the program
and trust the desktop configurations. Validation can evaluate Hyprland Lua.

The importer checks file hashes and relative links inside each profile,
preserves wallpaper and lock-screen assets, and publishes one private
snapshot directory under XDG_DATA_HOME/rice-manager. It leaves the old
profiles in place. Each reimport retains the previous snapshot on disk.

```sh
rice-manager import-rice
rice-manager doctor
rice-manager list
rice-manager preview "Example"
rice-manager plan "Example"
rice-manager use "Example"
rice-manager undo
```

The optional adapter uses Python 3 and the original session helper to apply
the verified snapshot. Keep the helper and original store installed. They
coordinate Quickshell or modular services, the current profile, per-profile
Vim configuration, shortcuts and undo. Reimport after reviewing any changes
made with the old manager. The two stores have separate undo histories.
Reset an active native profile before using imported profiles. Avoid
simultaneous changes by the old manager or its scheduler.

Use `next`, `prev`, `favorite NAME`, and `check NAME` with either collection.
The gallery can save a full imported setup under a fresh name. The following
commands delegate to the earlier installation when enabled.

```sh
rice-manager legacy save "My snapshot"
rice-manager legacy create "My desktop" --base "Example" --bar waybar --launcher rofi
rice-manager legacy capture
rice-manager legacy clear-preview
rice-manager legacy schedule --day "Day" --night "Night"
rice-manager legacy schedule-off
```

Capture saves the focused monitor locally. Scheduling requires two compatible
Quickshell profiles. The adapter also accepts start, launch and tick. The
original manager itself is not distributed with this project.

See [CONTRIBUTING.md](CONTRIBUTING.md) to add a desktop adapter or test case.

## License

[MIT](LICENSE)

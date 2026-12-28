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
leaving the session to manage a different window manager. File profiles
reload the current desktop. Full Hyprland profiles can also manage services.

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

## Full Hyprland collections

The optional full-profile engine is implemented in Rust. It reads the earlier
Rice directory layout directly. You need the configuration files, Hyprland with
Lua support, coreutils, rsync, loginctl and the programs used by the profile.
Full profiles can start Quickshell ii or manage services through systemd user
units. For fresh installs without a collection, use the file-based workflow above.

Only import trusted profiles. Hyprland can evaluate Lua during validation,
and desktop configurations can launch applications. Back up your home
configuration first. The importer validates manifests and relative symlinks,
then stores a private snapshot under XDG_DATA_HOME/rice-manager. Reimport
after reviewing source changes. Older snapshots are retained locally.

Keep ~/.local/share/rice for source profiles, active components, the Vim
integration, previews and undo. Existing hotkeys may call ~/.local/bin/rice.
After backing up that executable, point it to the installed rice-manager binary.
The short name accepts the older full-profile save syntax.

```sh
rice-manager import-rice
rice-manager doctor
rice-manager list
rice-manager preview "Example"
rice-manager plan "Example"
rice-manager use "Example"
rice-manager undo
```

A full switch synchronizes managed configuration trees. This can remove files
absent from the selected profile. Monitor definitions, workspaces and hypridle
stay local. Each profile can carry its own lock screen. Run recovery from the
same unlocked session after an interrupted switch. The file-based and full
collections have separate undo histories. Reset an active file profile before
switching to a full one.

Use `next`, `prev`, `favorite NAME`, and `check NAME` with either collection.
The gallery can also save a full setup under a fresh name.

```sh
rice-manager full save "My snapshot"
rice-manager create "My desktop" --base "Example" --bar waybar --launcher rofi
rice-manager capture
rice-manager clear-preview
rice-manager schedule --day "Day" --night "Night"
rice-manager schedule-off
```

Use `--from-dir` to include component directories and `--vim` for a profile
override. The optional `--style` importer accepts selected numeric and border
color settings from older Hyprland configs. Use `--lua` only with trusted Lua.
Capture uses grim on the focused monitor and stores a local image. Scheduling
requires two Quickshell ii profiles and a user systemd instance. The timer
runs ~/.local/bin/rice-manager tick. Modular profiles use start and launch
for session startup and the application launcher.

See [CONTRIBUTING.md](CONTRIBUTING.md) to add a desktop adapter or test case.

## License

[MIT](LICENSE)

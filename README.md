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
| Niri | niri validate and compositor file watching | niri, NIRI_SOCKET |
| Qtile | qtile cmd-obj reload_config | qtile, named Qtile session |
| bspwm, AwesomeWM | File changes only | Named bspwm or awesome session |
| Generic | File changes only | Applications must reread their files |

With no --wm, save uses session detection. Run `rice-manager detect` to see
the result. Missing or ambiguous session markers select generic mode. Use
`rice-manager doctor` to check availability. Adapter tests simulate IPC.
Live behavior depends on your compositor, version and configuration.

Use a profile within its desktop session. Run `rice-manager reset` before
leaving the session to manage a different window manager. File profiles
reload the current desktop. Full Hyprland profiles can also manage services.

## Build on Arch Linux

Build a local Arch package from this checkout. The build runs tests with
temporary data. Use a regular user account for makepkg.

```sh
sudo pacman -S --needed base-devel rust cmake qt6-base rsync desktop-file-utils
(cd packaging/arch && makepkg --cleanbuild --clean)
sh tests/arch-package.sh packaging/arch/rice-manager-0.2.0-1-"$(uname -m)".pkg.tar.zst
```

The PKGBUILD uses the checkout and is intended for local builds. Install the
result with pacman -U. If a previous local build is installed, check which
binary is first on PATH with `type -a rice-manager`.

### Manual installation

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
rice-manager save Work --wm sway --require waybar sway/config waybar/style.css
rice-manager check Work
rice-manager plan Work
rice-manager menu Work
```

Use `--preview /path/to/screenshot.png` with save for an actual preview.
Without a screenshot the gallery shows a generic illustration.
The current gallery uses German labels. Use `rice-manager --help` for CLI commands.

## Portable profiles

Use the gallery's **Profile** menu to import or export a directory.
Import adds a profile to the local catalog. Activation is a separate step.
Use the CLI to list the files, declare required programs or resolve name
collisions. These examples assume a Sway setup running Waybar.

```sh
rice-manager detect
rice-manager save Work --wm sway --require waybar sway/config waybar/style.css
rice-manager export Work ./work-bundle
rice-manager inspect ./work-bundle
rice-manager import ./work-bundle --name "Work copy"
rice-manager plan "Work copy"
```

The manager checks required executable names on PATH before applying a
profile. It never installs dependencies. Inspect verifies paths and SHA-256
checksums. Review file contents yourself before use. A desktop configuration
can run programs when loaded. Checksum validation cannot prove authorship.

Each bundle contains a UTF-8 rice.toml manifest, files below config/ and an
optional preview image named preview. Screenshots saved with file profiles
are included in exports. Full Hyprland profiles require explicit file
selection. For example, to share just two theme files, run

```sh
rice-manager export "Example" ./example-lock --file hypr/hyprlock.conf --file hypr/hyprlock/colors.conf
```

The result is a file profile. Full-profile services, other files, linked
assets, shell shortcuts and the rest of the session are outside the bundle.
Review absolute paths, embedded credentials and any scripts referenced by
the selected files. The manager excludes known monitor, workspace and idle
filenames, but hardware settings embedded in other files remain unchanged.

### Version 1 format

The offline reader supports a line-oriented TOML subset with one field per
line, double-quoted strings, one-line arrays of program names, whole-line
comments and repeated `[[files]]` tables. Use export to generate the
manifest. This example describes an empty file named config/example/theme.

```toml
version = 1
name = "Example"
wm = "generic"
requires = []

[[files]]
path = "example/theme"
sha256 = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
executable = false
```

An optional top-level preview_sha256 records the preview hash. Imports use
private permissions, 0600 for regular files and 0700 for executable files.
Limits are 4096 files, 32 MiB per file or preview, 256 MiB total configuration
data and a 1 MiB manifest. Imports reject duplicate paths, symlinks, parent
traversal, unknown fields, mismatched checksums and existing profile names.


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

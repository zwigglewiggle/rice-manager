# Rice Manager

Save a desktop setup, preview other profiles and switch from a Qt gallery or
the Rust CLI. Review what will change, keep local edits and return to the
previous configuration with one command.

**Beta · 0.3.0-beta.1** · Linux · MIT · English and German gallery

![Rice Manager showing a simulated desktop with the Tidal Glass palette](docs/gallery.png)

The screenshot shows the running gallery. The landscape and terminal in its
preview are a simulation. Use a screenshot for an exact view of your desktop.

## Install on Arch Linux

From a clean checkout, build the local package as a regular user.

```sh
(
  set -eu
  sudo pacman -S --needed base-devel rust cmake qt6-base qt6-tools rsync vim desktop-file-utils
  (cd packaging/arch && makepkg --cleanbuild --clean)
  pkg="packaging/arch/rice-manager-0.3.0beta1-1-$(uname -m).pkg.tar.zst"
  sh tests/arch-package.sh "$pkg"
  sudo pacman -U "$pkg"
  type -a rice-manager
  rice-manager --version
)
```

A copy in `~/.local/bin` can precede the packaged executable. Install the CLI
and gallery together. Check `rice-manager --version` before migrating. For
a source install, build the CLI first. Skip the CMake steps for CLI-only use.

```sh
(
  set -eu
  cargo build --release --locked
  cmake -S . -B build -DCMAKE_BUILD_TYPE=Release
  cmake --build build --parallel 3
  install -Dm755 target/release/rice-manager "$HOME/.local/bin/rice-manager"
  cmake --install build --prefix "$HOME/.local"
)
```

Run `rice-manager menu` to open the gallery. The Qt application uses the adjacent `rice-manager` executable.
Set `RICE_LANG=de` or `RICE_LANG=en` to override the system locale.
The release workflow can build AUR recipes for the GUI and CLI-only variants.
See [packaging](docs/releasing.md) for availability and local verification.

## First use

Back up your files independently. Review [security and recovery](SECURITY.md)
before trying a third-party setup. Desktop configuration files can run code.
The manager does not install dependencies.

1. Open **New profile** and select files or folders in your configuration
   directory. Save your starting point before experimenting.
2. Select another profile or open **Community**. A local folder containing
   `rice.toml` can be dropped on the gallery. Review and import it.
3. Inspect the preview. Use **…** to compare, update, rename or export the
   selected profile. **Apply profile** shows a plan before changing files.
4. Use **Undo** to reverse the last operation or **Reset session** to restore
   the files from before activation. Backups are available from the main menu.

### Try it without changing your desktop

This example uses an isolated home, file-only profiles and no desktop IPC.

```sh
(
  set -eu
  demo=$(mktemp -d)
  trap 'rm -rf "$demo"' EXIT
  export HOME="$demo" XDG_CONFIG_HOME="$demo/config" XDG_DATA_HOME="$demo/data"
  mkdir -p "$XDG_CONFIG_HOME/example"
  echo dark > "$XDG_CONFIG_HOME/example/theme"
  rice-manager save Dark --wm generic example/
  echo light > "$XDG_CONFIG_HOME/example/theme"
  rice-manager save Light --wm generic example/
  rice-manager plan Dark
  rice-manager use Dark
  rice-manager backup my-dark-copy
  rice-manager diff Light --text
  rice-manager undo
  cat "$XDG_CONFIG_HOME/example/theme"
)
```

### Community profiles

![German gallery in Community mode](docs/community.png)

Copper Grove, Plum Dusk and Tidal Glass are original color presets bundled
with this project. They provide Kitty, Waybar and Rofi snippets and six
preview colors. They are applied as overlays, so your active profile and its
layout stay in place. Review
`kitty/current-theme.conf` before switching. To load the snippets, include
`current-theme.conf` from Kitty, import `rice-colors.css` in Waybar CSS and
use `@import "rice.rasi"` in Rofi. Waybar exposes names such as
`@rice_bg` and `@rice_accent`. Restart applications that need it.

Use `rice-manager community --json` to list verified local folders. Add your
own under `$XDG_DATA_HOME/rice-manager/community/<folder>/` or submit a
[community contribution](CONTRIBUTING.md). Browsing is offline. Community
entries are never activated automatically.

### Overlays

An overlay changes only its own files on top of the active profile, or on
top of your current files if no profile is active. One overlay can be active
at a time. Applying another one replaces it. Switching to a regular profile
ends the overlay.

```sh
rice-manager save Mint --overlay kitty/current-theme.conf waybar/colors.css
rice-manager use Mint
rice-manager clear-overlay
```

`clear-overlay` restores the files underneath. Remove the overlay before
updating or deleting its base profile. In the gallery, use the overlay
option in **New profile** and **Remove overlay…** in the main menu.

`next` and `prev` cycle alphabetically through compatible base profiles.
With an overlay active, cycling starts from the profile underneath. If
there is no base, the first or last compatible profile is selected. Use
`rice-manager use NAME` to select an overlay directly.

## CLI guide

Use configuration paths relative to `$XDG_CONFIG_HOME` (default
`~/.config`). Paths with spaces are supported. A trailing slash on a
directory is optional. Exact exclusions also apply to children.

```sh
rice-manager detect
rice-manager doctor
rice-manager save Work --wm sway --require waybar --reload waybar \
    --exclude sway/private --wallpaper ~/Pictures/work.jpg --backend swww \
    --preview ~/Pictures/work-screen.png sway/ waybar/ kitty/kitty.conf
rice-manager plan Work
rice-manager diff Work --text
rice-manager use Work
rice-manager favorite Work
rice-manager capture
rice-manager backup BeforeEdits
rice-manager update Work
rice-manager rename Work Studio
rice-manager list
rice-manager reset
rice-manager restore BeforeEdits
```

| Command | Behavior |
| --- | --- |
| `list`, `catalog`, `doctor`, `check [NAME]` | Names, gallery metadata, diagnostics and integrity checks |
| `plan NAME`, `plan --undo`, `plan --reset`, `plan --clear-overlay`, `plan --restore ID` | Read-only report of affected files, changes, dependencies and reload |
| `diff [NAME] [--text]` | Compare saved files with live files, including modes and extra files under selected folders |
| `use NAME` | Select a profile or overlay for the current desktop |
| `next`, `prev` | Cycle through compatible base profiles, skipping overlays |
| `save NAME --overlay FILES`, `clear-overlay` | Create an overlay or remove the active one |
| `update [NAME]` | Replace a saved snapshot from its live sources. Defaults to the active profile |
| `backup [ID]`, `backups`, `restore ID` | Keep and restore named snapshots of managed files |
| `forget-backup ID`, `delete NAME` | Remove a backup or an inactive profile |
| `backups --keep-rescues N [--prune]` | List, or with `--prune` remove, all but the newest N automatic rescue backups |
| `undo`, `reset`, `recover [--files-only]` | Reverse the previous switch, restore originals or resolve an interrupted transaction |
| `gc --dry-run`, `gc --prune` | Report unreferenced objects or explicitly remove them |

Local edits block a switch, reset or undo. Review `diff`, save a new profile
or run `update`. Explicit `--force` creates a named rescue backup before
replacement. Deleting the active profile with `--force` resets it first.
Disable the timer before deleting either scheduled profile.

File profiles restore outgoing-only files to their previous contents.
Unmanaged extra files are left in place. Directory membership is recalculated
on update. New snapshots omit known monitor, workspace and idle files.
Files with embedded machine settings still need review.

## Desktop support

| Session | Action | Requirements |
| --- | --- | --- |
| Hyprland | Reload, then inspect config errors | `hyprctl`, running instance |
| Sway | IPC reload | `swaymsg`, `SWAYSOCK` |
| i3 | IPC reload | `i3-msg`, X11 session |
| Niri | Validate, compositor watches files | `niri`, `NIRI_SOCKET` |
| Qtile | IPC reload_config | `qtile`, named X11 or Wayland session |
| bspwm, Awesome | File changes only | Named session |
| Generic | File changes only | Applications must reread the files |

Unknown or ambiguous sessions default to generic when saving. A switch
through a generic profile retains an existing desktop binding until reset.
Run `reset` before changing window managers. A matching environment and
functional IPC are required. The test matrix distinguishes simulated
clients from real headless sessions. Desktop versions and personal configs vary.

Niri prevalidation stages selected Niri files when a new `niri/config.kdl`
is present. Include referenced files in the profile. Relative includes
outside those files can fail prevalidation. A failed WM reload attempts
rollback. Optional refresh failures print warnings.

### Application refreshes and previews

- `--reload waybar,mako,dunst,kitty,swaync,foot` selects fixed operations.
  Choose only the applications you use. Waybar and Kitty use signals limited
  to your user and display. Foot checks configuration for new terminals.
- `--wallpaper PATH --backend awww|swww|swaybg|hyprpaper|feh|none`.
  The default is preview only. Start the relevant daemon beforehand.
  The hyprpaper backend needs version 0.8 or later.
  Swaybg uses a dedicated systemd user unit. External wallpaper state from
  before the first profile cannot generally be recovered.
- `--palette '#112233,#eeeeee,#85efcc,#ffcb88,#abceff,#ff7788'` or
  `--palette-file colors.json` accepts six colors, Matugen or pywal data.
  Selected `colors.json` files are also checked when saving. The gallery
  marks sample colors and warns about enlargement or cropping.
- `capture` and `save --capture` use grim on Wayland or maim/scrot on X11.
  They require an unlocked logind session. On Hyprland the focused output is
  selected. Review visible windows before capturing.
- `set-preview NAME FILE` and `clear-preview [NAME]` manage screenshots.

For Vim, install the optional [plugin](integrations/rice.vim) in
`~/.vim/plugin/rice.vim` after backing up any older integration. The packaged
copy is in `/usr/share/rice-manager/rice.vim`. Enable `termguicolors`.
A trusted local `--vim PATH` override takes precedence over palette colors.
Use `:RiceReload` to refresh manually. Vim can execute arbitrary script
commands. Avoid running the old and new plugins together.

### Day and night

```sh
rice-manager schedule --day Work --night Evening --day-at 07:00 --night-at 20:00
rice-manager schedule --json
```

The timer is opt-in. It uses systemd user units and local time. Only an
unlocked, active session already using one of the two profiles can switch.
Missing IPC or local edits prevent automatic changes. Reconfigure after
moving the binary.

The timer switches once per day or night period and catches up after sleep
or a late login. A manual selection wins until the next period, including
a choice made before the first timer check. Changing the schedule starts
a fresh check. An unscheduled profile or overlay pauses the timer. The
gallery and `plan` show this before you switch. To keep one layout all day,
schedule two overlays and activate one of them over the desired base.

If a switch would replace local edits, the timer waits. Open **Day and
night…** in the gallery or run `rice-manager schedule --json` to see the
affected paths. When `notify-send` is available the timer also requests one
desktop notification per blocked period. It omits file names and contents.
Review the files with `rice-manager diff` and back them up. Save changes
you want to keep with `update` on the appropriate active profile or revert
them yourself. The timer checks again within about five minutes. It never
forces a switch. Use `rice-manager schedule-off` to disable the timer.

The systemd user manager needs the variables of your current session. Start
`rice-manager session-ready` from your desktop's autostart, for example
`exec rice-manager session-ready` in Sway or i3. It passes on a fixed list of
display and IPC variables, then runs the timer check. It does nothing while
the timer is disabled. Rice Manager leaves your desktop’s autostart files
under your control.

## Portable folders

```sh
rice-manager export Work ./work-bundle --dry-run
rice-manager export Work ./work-bundle
rice-manager inspect ./work-bundle --json
rice-manager import ./work-bundle --name "Work copy"
rice-manager plan "Work copy"
```

Inspect shows hashes, risk flags and a bounded text preview in JSON mode.
Check original content before activation. Screenshots, wallpapers and local
paths can be private. Full profiles require explicit `--file` arguments and
export only selected configuration files. App reloads, custom Vim scripts,
service stacks and timers remain local. See [formats](docs/formats.md).

## Migrate a full Hyprland collection

Back up `~/.local/share/rice` and your desktop configuration. Resolve any
pending switch in the old version. Use the same user and XDG directories.

```sh
rice-manager migrate --dry-run
rice-manager migrate
rice-manager check
rice-manager backups
rice-manager plan "Original"
```

The dry run works on temporary copies and lists local edits that differ from
the active profile. A [step-by-step guide in German](docs/migration-de.md)
covers backup, installation, testing and the way back.

The `import-rice` alias performs the same one-time migration. The importer
checks the existing hashes and creates native v2 profiles, previews and
wallpaper objects. If a current profile is recorded, it captures live files
in `pre-migration` without changing the desktop. It leaves the old source
trees intact. Keep them until you have tested your configuration and checked
personal references, hotkeys and Vim overrides. Re-enable any old schedule
with the new binary. Existing hotkeys using `~/.local/bin/rice` need that
path to resolve to the new executable.

The trusted Hyprland adapter can mirror whole managed trees, including
per-profile lock screens. Files absent from the next full profile can be
removed. Check the plan. Quickshell ii and modular Waybar, AGS or Eww
sessions may require additional programs, logind and systemd user services.
The adapter keeps modular assets at `~/.local/share/rice/active`, uses the
Quickshell generated state directory and manages select Konsole and KDE color
files. Other desktops can use ordinary file profiles without this adapter.
Set `RICE_QS` or `RICE_POLKIT_AGENT` to an absolute executable path if
Quickshell or your polkit agent is not found automatically. For Quickshell
the adapter checks `RICE_QS`, then `~/.local/share/ii57/bin/qs`, then `qs`
on `PATH`. When returning from a modular setup, it runs the selected
executable with `--version` before stopping services. This catches loader
errors after Qt updates. QML and IPC still need to work at runtime.
Switching between a modular setup and Quickshell requires `setsid` from
util-linux. Rice Manager starts Quickshell in a new systemd user scope
so the shell can outlive a timer job. When leaving Quickshell, it waits
for the `ii` instance to exit before switching files.

```sh
rice-manager full save "My snapshot"
rice-manager create "Waybar test" --base Original --bar waybar --launcher rofi
rice-manager create "My setup" --base Original --from-dir ./components --bar waybar
```

## Storage and recovery

The private store is in `$XDG_DATA_HOME/rice-manager` (default
`~/.local/share/rice-manager`). A single lock protects the store. One undo
step is retained alongside named backups. Each file replacement is atomic.
Multiple files can change at different moments. Concurrent editors and
symlink-based configuration managers can conflict with this model. Use
chezmoi or Stow for separate paths if you use them for provisioning.

If the desktop stops working, switch to a TTY and read
[recovery instructions](SECURITY.md#if-switching-fails).
`rice-manager recover --files-only` restores the journal without desktop IPC.
Reload or restart the session afterwards.

[Contributing](CONTRIBUTING.md) · [MIT license](LICENSE)

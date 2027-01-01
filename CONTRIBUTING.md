# Contributing to Rice Manager

Issues and small pull requests are welcome. Include the desktop, versions,
what you expected and a minimal reproduction with synthetic files. Never
attach a personal store, session log or screenshot without redacting it.
See [security](SECURITY.md) for private reports.

## Local checks

Use Rust 1.89 or later, Qt 6 Widgets and LinguistTools, CMake, Clang, rsync,
Vim, jq and Bash. Build with Clang for clang-tidy so the compilation
database only contains options it understands.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked
cmake -S . -B build -DCMAKE_CXX_COMPILER=clang++ -DRICE_UI_TESTS=ON
cmake --build build --parallel 3
clang-format --dry-run --Werror gui/*.cpp gui/*.hpp tests/ui.cpp
clang-tidy -p build --checks='-*,clang-analyzer-core.*,bugprone-use-after-move,bugprone-unused-return-value' --warnings-as-errors='*' gui/*.cpp
sh tests/gallery.sh target/debug/rice-manager build/rice-gallery
bash tests/ui.sh target/debug/rice-manager build/rice-ui-test
bash tests/migration-guide.sh
sh tests/vim.sh target/debug/rice-manager
bash tests/render.sh target/debug/rice-manager build/rice-gallery build/screens
```

The normal suite uses temporary homes and mock IPC. The model test covers
overlay replacement, edits, failed switches, undo, backups and reset. Run
`RICE_MODEL_CASES=180 cargo test --locked --test roadmap model::` for a
longer deterministic run. Each failed trace prints its seed and steps.

For a real reload test install Sway or i3 with Xvfb and run the corresponding
command on a Linux machine that allows local sockets.

```sh
dbus-run-session bash tests/headless.sh target/debug/rice-manager sway
dbus-run-session bash tests/headless.sh target/debug/rice-manager i3
```

The hosted Ubuntu runner gives `tests/systemd-session.sh` a temporary
account with a separate user manager. It waits for the real timer, checks
login catch-up and verifies local edit protection. It also checks that a
shell started in a user scope outlives the timer service. A test logind
response stands in for an active seat. The script refuses normal user accounts.

The Arch CI job exercises Qtile and Niri with a real configuration change,
checks file round trips under bspwm and Awesome, runs the Hyprland Lua
parser with simulated IPC, and verifies the user units with systemd. The
migration guide test uses temporary homes and stubs the install commands.
The Wayland session test starts a private bus and a headless Sway output.
It checks real Quickshell IPC and pixels from Waybar and swaybg before
and after adding a second virtual output. It uses stub responses for Hyprland IPC, logind and the user service manager. It
does not lock the screen. Run these checks with the corresponding tools
installed.

```sh
bash tests/systemd-units.sh target/debug/rice-manager
bash tests/hypr-validate.sh target/debug/rice-manager
bash tests/wayland-session.sh target/debug/rice-manager
for desktop in qtile niri bspwm awesome; do
  dbus-run-session bash tests/arch-desktop.sh target/debug/rice-manager "$desktop"
done
```

For trusted old collections, `bash tests/session-matrix.sh BINARY DIRECTORY`
copies the source into a temporary home and simulates IPC. It expects the
original Quickshell layout and the configured polkit agent. It exercises
migration and file round trips without launching your desktop.

## Code map

- `src/store.rs` holds private content-addressed objects, path checks,
  shared read locks and exclusive writes.
- `src/profiles.rs` expands directory sources and compares snapshots.
- `src/transaction.rs` prepares file operations, verifies targets, records a
  journal and handles reload, undo and recovery. Every activation path goes
  through it. The overlay module tracks the underlying state. Keep plans
  deterministic and free of process execution.
- `src/maintenance.rs` handles named backups, metadata batches and cleanup.
- `src/integrity.rs` verifies objects referenced by active profiles, undo,
  backups, pending recovery and shared desktop assets before pruning.
- `src/bundle.rs` reads and writes bounded portable folders. It must not
  evaluate profile code or install dependencies.
- `src/desktop.rs` defines desktop adapters. Add a desktop variant and
  implement detection, requirements, description and reload. Test absent,
  ambiguous and matching sessions, failed IPC, reset and recovery. Document
  which cases were verified against a running compositor.
- `src/hypr/` contains the trusted full-session adapter, generator and legacy
  importer. Keep desktop-specific assumptions here.
- `src/reload.rs` manages optional integrations. Use fixed command argument
  lists. Keep application errors distinct from compositor errors.
- `src/schedule.rs` manages opt-in user timers. `src/schedule/status.rs`
  reports pauses, manual choices and unresolved local changes.
- `gui/` contains Qt Widgets. Keep backend calls asynchronous. Use structured
  JSON, plain text for imported strings and translated UI messages.

Use Qt Linguist to update German translations after changing the interface.

```sh
/usr/lib/qt6/bin/lupdate gui/*.cpp gui/*.hpp -no-obsolete -locations none -ts gui/rice_de.ts
```

Test both languages at small and large dimensions. `RICE_RENDER=out.png`,
`RICE_LANG=de`, `RICE_SIZE=720x470` and `RICE_TAB=community` support
repeatable gallery captures. Use synthetic data for public screenshots.

## Community bundles

Create a directory in `community/` containing one exported portable bundle.
Keep the submission small, original or explicitly redistributable. Provide
clear setup steps for required includes and programs. Include a six-color
palette and explain which files will change. Omit private paths, credentials,
machine settings, downloaded scripts, autostart entries and personal photos.
Inspect every file. The reviewer should be able to reproduce the bundle and
test import, activation and reset in a disposable home.

By contributing you agree to license your contribution under the repository's
[MIT license](LICENSE). For releases see [the maintainer checklist](docs/releasing.md).

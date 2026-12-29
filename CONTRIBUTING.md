# Contributing to Rice Manager

Use a feature branch and send a focused pull request against main. Include the
desktop version, steps to reproduce the issue and the results of your tests.
Remove usernames, credentials and personal paths from logs and screenshots.

## Local checks

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --locked
cargo build --locked
cmake -S . -B build
cmake --build build
sh tests/gallery.sh target/debug/rice-manager build/rice-gallery
```

## Adding a desktop

1. Add a variant to Desktop in src/desktop.rs. Keep existing serialized names stable.
2. Check for the session and its IPC client before modifying files. Use fixed
   commands and individual arguments. Return errors for failed reloads.
3. Implement Adapter in src/desktop.rs. The catalog supplies desktop names to the gallery. Document session markers and reload requirements in README.md.
4. Use temporary directories and fake IPC clients to cover success and rollback
   in tests/cli.rs. Never use your real desktop in automated tests.

## Project layout

- src/main.rs handles the CLI and launches the optional gallery.
- src/store.rs owns profile metadata, object storage and the JSON catalog.
- src/bundle.rs validates and serializes portable file profiles.
- src/transaction.rs implements switching, undo and recovery.
- src/desktop.rs isolates session detection and reload behavior.
- gui/gallery.cpp consumes the catalog and invokes the CLI through QProcess.

The gallery and CLI install together. Keep the CLI usable without Qt.
Do not commit user profiles, screenshots of private sessions, build artifacts
or third-party themes without redistribution rights.

## Full-profile tests

The migration and rollback tests require rsync, coreutils and a POSIX shell.
They run inside a temporary HOME with stub desktop clients. Keep the tests
independent of user sessions. The Rust modules under src/collection handle
Hyprland validation, component selection, service lifecycles and snapshots.
Use synthetic names and configurations for fixtures.

## Arch packaging

Keep Cargo.toml, Cargo.lock and packaging/arch/PKGBUILD versions aligned.
Use a clean checkout and run makepkg in packaging/arch. Test the resulting
package from the project root using sh tests/arch-package.sh and its path.
The Arch CI job builds as a non-root user and extracts the package into a
temporary directory. The test does not require a graphical login.

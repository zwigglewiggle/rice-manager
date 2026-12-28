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
3. Add the option to the gallery and document requirements in README.md.
4. Use temporary directories and fake IPC clients to cover success and rollback
   in tests/cli.rs. Never use your real desktop in automated tests.

## Project layout

- src/main.rs handles the CLI and launches the optional gallery.
- src/store.rs owns profile metadata, object storage and the JSON catalog.
- src/transaction.rs implements switching, undo and recovery.
- src/desktop.rs isolates session detection and reload behavior.
- gui/gallery.cpp consumes the catalog and invokes the CLI through QProcess.

The gallery and CLI install together. Keep the CLI usable without Qt.
Do not commit user profiles, screenshots of private sessions, build artifacts
or third-party themes without redistribution rights.

## Compatibility tests

The migration test uses a stub in an isolated HOME and requires Python 3.
Keep the optional session adapter in src/session.py small. Native profile
management must work without the older installation. Avoid embedding local
profile names or session paths in fixtures.

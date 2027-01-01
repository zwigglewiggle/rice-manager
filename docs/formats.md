# Storage and CLI reports

## Portable bundle v1

The root contains a UTF-8 TOML manifest, a `config/` directory, and optional
image files `preview` and `wallpaper`. This example describes an empty
`config/example/theme` file.

```toml
version = 1
name = "Example"
wm = "generic"
requires = []
palette = ["#112233", "#eeeeee", "#74e0bd", "#ffcb88", "#abceff", "#ff7788"]

[[files]]
path = "example/theme"
sha256 = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
executable = false
```

The optional top-level `preview_sha256` and `wallpaper_sha256` fields
reference the two image files. The optional palette lists background,
foreground, primary, secondary, tertiary and error colors. The optional
`overlay = true` marks a profile that is applied over the active one. Versions
before 0.3.0 reject this field. Import sets
private file permissions of 0600 or 0700. Paths must be relative and cannot
include empty, dot, parent or linked components. Import rejects duplicates,
unknown fields, invalid dependency names and unsupported versions. Config
files have a 32 MiB individual and 256 MiB combined limit. Each image has
a 32 MiB limit. Manifests have a 1 MiB and 4096-entry limit.

## Local v2 store

The private directory uses `profiles/NAME.json` and `objects/SHA256`.
A v1 manifest with `wm`, `files`, `preview` and `requires` remains readable.
A v2 profile adds original `sources`, exact path `excludes`, `effects`
and optional attribution. Folder sources end with a slash. A file descriptor
stores its hash and permission bits. For the trusted Hyprland adapter only,
a relative icon link may refer to a stored link destination. Reserved
`@home/` keys are limited to specific user data subtrees.

`state.json` tracks the active profile, original files, bound session,
expected post-switch contents, the profile underneath an active overlay and a
single undo change. A missing file is
represented by JSON null. `pending.json` stores the pre-switch state and
rollback change. Once committed, a transaction deletes its journal. A
crash while renaming or updating may leave `maintenance.json`. Run
`recover` to replay it. `backups/ID.json` pins named snapshots independently
of undo. `gc --prune` only targets unreferenced objects. Editing metadata
manually can invalidate recovery.

## Machine-readable commands

| Command | Result |
| --- | --- |
| `list --json`, `backups --json` | Sorted array of names |
| `catalog` | Active name, undo and recovery flags, detected desktop, supported operations, schedule and profile rows |
| `doctor --json` | Desktop dependencies, store and profile checks |
| `plan NAME --json` | Review ID, file statuses, dirty paths, dependencies, reload action and projected schedule |
| `schedule --json` | Current timer settings and status, or `null` when unconfigured |
| `diff [NAME] --text --json` | File statuses and bounded changes for small UTF-8 files |
| `inspect FOLDER --json` | Review ID, paths, checksums, warnings and bounded contents |
| `export NAME DIR --dry-run --json` | Export review ID and warnings before writing |
| `community --json` | Locally available bundles with verified manifests |
| `migrate --dry-run --json` | Review ID, profiles, local edits and planned backups |
| `check --json` | Verified profiles, backups and object count |
| `gc --dry-run --json` | List and combined size of unreachable objects |

### Schedule status

The `schedule` field in `catalog` and `plan` uses the same structure as
`schedule --json`. A plan describes the state after the proposed switch.
Reports read the local settings and managed unit files without starting
systemd or a desktop client. The `status` field describes the local policy.
Use `systemctl --user status rice-day-night.timer` to check the running timer.

| Status | Meaning |
| --- | --- |
| `ready` | The profile belongs to the scheduled pair and has no known block |
| `overlay` | The active overlay falls outside the scheduled pair |
| `outside_pair` | Neither scheduled profile is active |
| `local_changes` | A switch was blocked. See the unresolved paths in `blocked_paths` |
| `unavailable` | Managed unit files are missing or have been replaced |
| `invalid` | The local timer configuration could not be read or validated |

The `day`, `night`, `morning` and `evening` fields hold the configured
profiles and local times. `target` follows the local clock. A manual
selection may differ from it. `handled` is an internal period identifier.
Treat the optional `hint` as display text.

### Review IDs

Pass the returned ID using `--reviewed ID` to `import`, `export`, `use`,
`undo`, `reset`, `clear-overlay`, `restore` or `migrate` after reviewing the corresponding report.
The command rejects a stale review. This ID binds a local preview to the
subsequent operation. It does not authenticate a publisher.

JSON reports use stable English protocol values. Human diagnostics go to
stderr on failure. Import previews include at most 64 KiB of text per file,
1 MiB in total. The `truncated` flag indicates a shortened preview. Text
diffs use one changed span per file and omit binary or large contents.

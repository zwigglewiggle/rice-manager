# Security and recovery

Rice Manager is for trusted user configurations. It runs with the privileges of
the current user. Avoid running it as root. Keep an independent backup of your
home directory before testing a new release, migrating a session or trying a
third-party rice.

## What to review

Inspect a bundle before importing it. Review its original files, referenced
programs and includes. Read the plan and the text diff before activation.
Checksums detect damage. Anyone who changes a file can also produce a new
manifest. A successful check gives no assurance about authorship or safety.

- A portable folder cannot declare install hooks, shell commands as reloaders,
  arbitrary service names or a full session. The manifest is limited to known
  fields. Several startup locations and machine-specific files are blocked.
- A configuration can execute arbitrary programs through its owner application.
  Examples include compositor startup commands, Vim scripts, Waybar modules,
  Lua and Python. Even a theme can include additional configuration. Warnings
  are heuristic. Review binary files and any omitted text separately.
- A gallery preview can feed untrusted image data to Qt decoders. Use a
  maintained Qt installation. The gallery does not fetch files from the web.
- Full session activation evaluates trusted Hyprland Lua during validation.
  Temporary directories isolate files, but do not sandbox code. The optional
  Vim integration sources trusted local overrides. Use it only with scripts
  you have reviewed.
- Standalone imports, migration, catalog, diff and plan do not start a
  compositor or run profile programs. Activation, verification by the desktop,
  scheduled switches and running applications may have external effects.

## Files and state

The store and its metadata are trusted local state. Keep them private and
writable only by your user. Use trusted values for PATH, HOME, XDG and session
environment variables. Avoid concurrent editors, automatic dotfile sync,
network filesystems and untrusted writers while switching. A store lock
coordinates Rice Manager processes. It cannot stop another program from
modifying paths between checks and writes.

Configuration targets must be regular files outside the store. Portable and
ordinary file profiles reject symlinks. The full-session importer makes a
narrow exception for internal relative Quickshell icon links. It also manages
the specific state and application data paths described in the README.
Symlink-based home managers should use separate targets.

Snapshots preserve bytes, absence and Unix permission bits. Owners, hard-link
relationships, timestamps, ACLs and extended attributes are outside the
snapshot format. Replacing several files is observable between operations.
A successful rollback restores managed files. It cannot reverse arbitrary
process, network, wallpaper, application or service side effects. Optional app
refreshes are best effort.

## Privacy

The store can contain credentials, wallpaper images, chat windows in
screenshots, old configurations and unsaved edits. Export into a private
directory. Check the resulting files and rights before sharing. Run
`export --dry-run` to see warnings before writing them. Reviewers should
never ask for a complete store, home directory or raw journal.

After deleting a profile, backups and undo history can still hold its bytes.
Review `backups`, `forget-backup` and `gc --dry-run` before using
`gc --prune`. Removing a file does not guarantee secure erasure.

## If switching fails

1. Stop other writers. Preserve a private copy of the live configuration and
   the complete store if any files may have changed since the interruption.
2. Run `rice-manager doctor`. A pending journal blocks normal mutations.
3. Run `rice-manager recover` from the original unlocked desktop.
   If IPC is unavailable, use `rice-manager recover --files-only` from a TTY
   with the same user and XDG paths. Restart or reload the session afterwards.
4. If verification fails, keep the journal. Recover damaged objects from an
   independent backup. Never run cleanup to work around an integrity error.

## Reporting

Use GitHub private vulnerability reporting if available. Otherwise open an
issue asking the maintainer for a private channel without disclosing details.
Include the version, desktop and a minimal synthetic example. Redact personal
data, environment values and local paths.

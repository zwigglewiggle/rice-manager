#!/bin/bash
# Exercise the published Bash snippets in a disposable home. All installation
# commands are stubs. Never install a binary or activate a desktop here.
set -euo pipefail
root=$(mktemp -d)
trap 'rm -rf -- "$root"' EXIT
export HOME="$root/test home" PATH="$root/bin:/usr/bin:/bin"
unset XDG_CONFIG_HOME XDG_DATA_HOME XDG_STATE_HOME XDG_CACHE_HOME
mkdir -p "$HOME/.config/app" "$HOME/.local/bin" "$HOME/.local/share/"{rice,rice-manager} "$root/bin"
printf 'before\n' >"$HOME/.config/app/file with spaces"
ln -s rice-manager "$HOME/.local/bin/rice"
export LOG="$root/calls"

# Extract the exact code the reader runs, keeping each block independent.
awk -v out="$root" '
    /^```bash$/ { n++; active=1; next }
    /^```$/ { active=0; next }
    active { print > (out "/" n ".sh") }
    END { if (n != 6) exit 1 }
' docs/migration-de.md
awk '
    /^```sh$/ { n++; active=1; next }
    /^```$/ { active=0; next }
    active && n == 2 { print }
' README.md > "$root/source.sh"
grep -q '^ *cargo build' "$root/source.sh"

cat > "$root/bin/stub" <<'STUB'
#!/bin/bash
program=${0##*/}
echo "$program $*" >>"$LOG"
if [[ $program == "${FAIL:-}" ]]; then exit 7; fi
case "$program" in
    tar) [[ ${FAIL:-} != mktemp ]] || exit 8; exec /usr/bin/tar "$@" ;;
    sha256sum|mktemp) exec "/usr/bin/$program" "$@" ;;
    rice-manager) [[ $1 != migrate ]] || exit 1 ;;
esac
STUB
chmod 700 "$root/bin/stub"
for program in tar mktemp sha256sum cargo cmake install rice-manager; do
    ln -s stub "$root/bin/$program"
done
cd "$root"
export backup
export FAIL=""
bash 2.sh >good.log 2>&1 || { cat good.log; exit 1; }
backup=$(sed -n 's/^Sicherung unter //p' good.log)
test -n "$backup"
test "$(stat -c '%a' "$backup")" = 700
test -s "$backup/inhalt.txt"
bash 6.sh >restored.log
restore=$(sed -n 's/^Geprüfte Kopie unter //p' restored.log)
test -n "$restore"
cmp "$HOME/.config/app/file with spaces" "$restore/.config/app/file with spaces"
test "$(readlink "$restore/.local/bin/rice")" = rice-manager
test -d "$restore/.local/share/rice" && test -d "$restore/.local/share/rice-manager"

errors=0
reject() {
    local block=$1 failure=$2
    : >"$LOG"
    if FAIL=$failure bash "$block.sh" >bad.log 2>&1 ||
        grep -Eq '^(Sicherung unter|Geprüfte Kopie unter) ' bad.log; then
        echo "Step $block reported success after $failure failed." >&2
        errors=$((errors + 1))
    fi
}
reject 2 tar
reject 2 sha256sum
reject 2 mktemp
if grep -q '^tar ' "$LOG"; then
    echo "Backup continued without a destination." >&2
    errors=$((errors + 1))
fi
reject source cmake
if grep -q '^install ' "$LOG"; then
    echo "README installation started before the build finished." >&2
    errors=$((errors + 1))
fi
reject 3 cmake
if grep -q '^install ' "$LOG"; then
    echo "Installation continued after a failed build." >&2
    errors=$((errors + 1))
fi
printf '{"id":"fixture"}\n' > "$backup/vorschau.json"
reject 5 rice-manager
if grep -q '^rice-manager check' "$LOG"; then
    echo "The migration failed but the guide kept running." >&2
    errors=$((errors + 1))
fi
reject 6 tar
reject 6 mktemp
echo "damaged" >>"$backup/vorher.tar"
reject 6 checksum
if grep -q '^tar ' "$LOG"; then
    echo "Extraction started after a checksum failure." >&2
    errors=$((errors + 1))
fi
test "$errors" -eq 0
echo 'The migration guide preserves files and stops on errors.'

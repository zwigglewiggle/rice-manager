#!/bin/bash
# Real Hyprland Lua parser with synthetic files and no desktop IPC.
set -euo pipefail
app=$(realpath "$1")
export VALIDATOR
VALIDATOR=$(command -v Hyprland)
temp=$(mktemp -d)
trap 'rm -rf -- "$temp"' EXIT
export HOME=$temp PATH="$temp/bin:/usr/bin:/bin"
export XDG_CONFIG_HOME=$temp/.config XDG_DATA_HOME=$temp/.local/share
export XDG_RUNTIME_DIR=$temp/run XDG_CACHE_HOME=$temp/.cache XDG_STATE_HOME=$temp/.local/state
unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET DBUS_SESSION_BUS_ADDRESS RICE_QS RICE_POLKIT_AGENT
export HYPRLAND_INSTANCE_SIGNATURE=fixture XDG_SESSION_ID=fixture
old=$XDG_DATA_HOME/rice
mkdir -p "$temp/bin" "$temp/run" "$old/profiles"
chmod 700 "$temp/run"
cat > "$temp/bin/Hyprland" <<'STUB'
#!/bin/sh
test "$1" = --verify-config || exit 99
exec "$VALIDATOR" "$@"
STUB
cat > "$temp/bin/ipc" <<'STUB'
#!/bin/sh
case "${0##*/}" in
  loginctl) echo no ;;
  qs) test "$3" = ipc ;;
  hyprctl) echo "$*" >>"$HOME/calls" ;;
  *) exit 99 ;;
esac
STUB
chmod 700 "$temp/bin/Hyprland" "$temp/bin/ipc"
for tool in hyprctl qs loginctl; do ln -s ipc "$temp/bin/$tool"; done
for profile in Original Valid Invalid; do
    case "$profile" in Original) gap=4 ;; Valid) gap=8 ;; Invalid) gap= ;; esac
    (
        mkdir -p "$old/profiles/$profile"
        cd "$old/profiles/$profile"
        mkdir -p home/.config/{hypr,quickshell/ii,illogical-impulse} home/.local/state/quickshell/user/generated
        printf '{"name":"%s"}\n' "$profile" > info.json
        printf 'hl.config({general={gaps_out=%s}})\n' "$gap" > home/.config/hypr/hyprland.lua
        echo '{}' > home/.config/illogical-impulse/config.json
        echo '{}' > home/.local/state/quickshell/user/generated/colors.json
        echo '// Fixture' > home/.config/quickshell/ii/shell.qml
        find home info.json -type f -print0 | xargs -0 sha256sum |
            jq -Rn '[inputs | split("  ") | {key:.[1],value:.[0]}] | from_entries' > hashes.json
    )
done
cp -a "$old/profiles/Original/home/." "$HOME"
echo '"Original"' > "$old/current.json"
"$app" migrate
"$app" use Valid
grep -q 'gaps_out=8' "$HOME/.config/hypr/hyprland.lua"
if "$app" use Invalid >"$temp/invalid.log" 2>&1; then
    echo "The parser accepted invalid Lua." >&2
    exit 1
fi
grep -qi 'hyprland.lua' "$temp/invalid.log" || { cat "$temp/invalid.log" >&2; exit 1; }
test ! -e "$XDG_DATA_HOME/rice-manager/pending.json"
test "$(grep -c '^reload' "$temp/calls")" = 1
grep -q 'gaps_out=8' "$HOME/.config/hypr/hyprland.lua"
"$app" reset
grep -q 'gaps_out=4' "$HOME/.config/hypr/hyprland.lua"
echo "Hyprland accepted the valid profile and rejected invalid Lua before activation."

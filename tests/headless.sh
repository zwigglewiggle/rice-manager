#!/bin/bash
# Real IPC against disposable compositors. Refuse inherited session sockets.
set -euo pipefail
app=$(realpath "$1")
wm=$2
root=$(mktemp -d)
cleanup() {
    if [[ -n ${pid:-} ]]; then kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; fi
    if [[ -n ${xserver:-} ]]; then kill "$xserver" 2>/dev/null || true; wait "$xserver" 2>/dev/null || true; fi
    rm -rf "$root"
}
trap cleanup EXIT
unset SWAYSOCK I3SOCK HYPRLAND_INSTANCE_SIGNATURE WAYLAND_DISPLAY DISPLAY NIRI_SOCKET XDG_SESSION_DESKTOP DESKTOP_SESSION
export XDG_CURRENT_DESKTOP="$wm" HOME="$root" XDG_RUNTIME_DIR="$root/run"
export XDG_CONFIG_HOME="$root/config" XDG_DATA_HOME="$root/data" XDG_CACHE_HOME="$root/cache"
mkdir -p "$XDG_CONFIG_HOME/$wm" "$XDG_RUNTIME_DIR"
chmod 700 "$XDG_RUNTIME_DIR"
config="$XDG_CONFIG_HOME/$wm/config"
printf 'font pango:monospace 10\nset $rice base\n' > "$config"
case "$wm" in
    sway)
        export WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1
        sway -c "$config" > "$root/sway.log" 2>&1 &
        pid=$!
        for i in {1..100}; do
            sock=$(find "$XDG_RUNTIME_DIR" -type s -name 'sway-ipc*.sock' -print -quit)
            if [[ -n "$sock" ]] && swaymsg -s "$sock" -t get_version >/dev/null 2>&1; then break; fi
            sleep .1
        done
        export SWAYSOCK=$sock
        test -n "$SWAYSOCK" || { cat "$root/sway.log"; exit 1; }
        ipc=swaymsg
        ;;
    i3)
        Xvfb -displayfd 3 -screen 0 1280x720x24 -nolisten tcp 3>"$root/display" &
        xserver=$!
        for i in {1..100};do test -s "$root/display" && break; sleep .1;done
        test -s "$root/display"
        export DISPLAY=":$(cat "$root/display")"
        i3 -c "$config" >"$root/i3.log" 2>&1 &
        pid=$!
        for i in {1..100};do i3-msg -t get_version >/dev/null 2>&1 && break; sleep .1;done
        ipc=i3-msg
        ;;
    *) exit 2;;
esac
"$ipc" -t get_version
test "$("$app" detect)" = "$wm"
"$app" save Light "$wm/config"
printf 'font pango:monospace 10\nset $rice dark\n' > "$config"
"$app" save Dark --wm generic "$wm/config"
"$app" use Light
"$ipc" -t get_config | grep -q 'rice base'
"$app" use Dark
"$ipc" -t get_config | grep -q 'rice dark'
"$app" undo
"$ipc" -t get_config | grep -q 'rice base'
echo mint > "$XDG_CONFIG_HOME/accent"
"$app" save Mint --overlay accent
echo blue > "$XDG_CONFIG_HOME/accent"
"$app" use Mint
test "$(cat "$XDG_CONFIG_HOME/accent")" = mint
"$ipc" -t get_config | grep -q 'rice base'
"$app" clear-overlay
test "$(cat "$XDG_CONFIG_HOME/accent")" = blue
"$ipc" -t get_config | grep -q 'rice base'
"$app" reset
"$ipc" -t get_config | grep -q 'rice dark'
echo "$wm real IPC round trip passed"

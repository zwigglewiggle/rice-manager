#!/bin/bash
# Real desktop clients with a disposable X server. Only the logind unlock
# response used for screenshots is simulated. Never inherit a session socket.
set -euo pipefail
test "$#" -eq 2
app=$(realpath "$1")
wm=$2
case "$wm" in qtile|bspwm|awesome|niri) ;; *) exit 2 ;; esac
command -v "$wm" Xvfb xprop jq maim
root=$(mktemp -d)
cleanup() {
    local status=$?
    if [[ -n ${pid:-} ]]; then kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; fi
    if [[ -n ${xserver:-} ]]; then kill "$xserver" 2>/dev/null || true; wait "$xserver" 2>/dev/null || true; fi
    if (( status )); then
        tail -n 40 "$root"/*.log || true
        if test -f "$root/cache/qtile/qtile.log"; then tail -n 30 "$root/cache/qtile/qtile.log"; fi
    fi
    rm -rf -- "$root"
}
trap cleanup EXIT
unset DISPLAY XAUTHORITY I3SOCK SWAYSOCK BSPWM_SOCKET HYPRLAND_INSTANCE_SIGNATURE
unset WAYLAND_DISPLAY WAYLAND_SOCKET NIRI_SOCKET XDG_SESSION_DESKTOP DESKTOP_SESSION
export HOME=$root XDG_CONFIG_HOME=$root/config XDG_CACHE_HOME=$root/cache XDG_STATE_HOME=$root/state
export XDG_RUNTIME_DIR=$root/run XDG_DATA_HOME=$root/data XDG_CURRENT_DESKTOP=$wm
export LIBGL_ALWAYS_SOFTWARE=1 GSETTINGS_BACKEND=memory XDG_SESSION_TYPE=x11
mkdir -p "$root/bin" "$root/run" "$root/cache" "$root/config/$wm"
chmod 700 "$root/run"
Xvfb -displayfd 3 -screen 0 1280x720x24 -noreset -nolisten tcp 3>"$root/display" >"$root/x.log" 2>&1 &
xserver=$!
for i in {1..100}; do test -s "$root/display" && break; sleep .1; done
test -s "$root/display"
export DISPLAY=":$(cat "$root/display")"

# Isolate the simulated lock query to this test process.
cat > "$root/bin/loginctl" <<'STUB'
#!/bin/sh
test "$1" = show-session && test "$4" = LockedHint || exit 1
echo no
STUB
chmod 700 "$root/bin/loginctl"
export PATH="$root/bin:$PATH"

config="$root/config/$wm"
file="$wm/theme"
case "$wm" in
    qtile)
        # Observe a real config reload via the active group's layout.
        file=qtile/config.py
        printf 'from libqtile import layout\nlayouts = [layout.Max()]\n' > "$config/config.py"
        qtile start -b x11 -c "$config/config.py" >"$root/desktop.log" 2>&1 &
        pid=$!
        ;;
    bspwm)
        printf '#!/bin/sh\nbspc monitor -d one two\n' > "$config/bspwmrc"
        chmod 700 "$config/bspwmrc"
        bspwm -c "$config/bspwmrc" >"$root/desktop.log" 2>&1 &
        pid=$!
        ;;
    awesome)
        printf 'local awful = require("awful")\nawful.tag({"one"}, screen[1], awful.layout.suit.max)\n' > "$config/rc.lua"
        awesome -c "$config/rc.lua" >"$root/desktop.log" 2>&1 &
        pid=$!
        ;;
    niri)
        file=niri/config.kdl
        printf 'input {\n keyboard {\n  xkb {\n   layout "us"\n  }\n }\n}\n' > "$config/config.kdl"
        niri validate -c "$config/config.kdl"
        niri >"$root/desktop.log" 2>&1 &
        pid=$!
        for i in {1..100}; do
            kill -0 "$pid"
            sock=$(find "$root/run" -type s -name 'niri.*.sock' -print -quit)
            if [[ -n "$sock" ]]; then break; fi
            sleep .1
        done
        test -n "$sock"
        export NIRI_SOCKET=$sock
        ;;
esac
check_live() {
    case "$wm" in
        qtile) qtile cmd-obj -o layout -f info 2>/dev/null | grep -qi "$1" ;;
        niri) niri msg --json keyboard-layouts | jq -e --arg layout "$1" '.names[0] | contains($layout)' >/dev/null ;;
        bspwm) bspc query -D --names | grep -qx one ;;
        awesome) xprop -root _NET_SUPPORTING_WM_CHECK | grep -q 'window id' ;;
    esac
}
wait_live() {
    for i in {1..80}; do
        kill -0 "$pid"
        if check_live "$1"; then return; fi
        sleep .15
    done
    echo "$wm failed to acknowledge $1" >&2
    return 1
}
start=ready
next=ready
case "$wm" in
    niri) start=English; next=German ;;
    qtile) start=max; next=monadtall ;;
    *) echo plain > "$root/config/$file" ;;
esac
wait_live "$start"
test "$("$app" detect)" = "$wm"
"$app" save Original "$file"
case "$wm" in
    niri) sed -i 's/"us"/"de"/' "$root/config/$file" ;;
    qtile) sed -i 's/layout.Max()/layout.MonadTall()/' "$root/config/$file" ;;
    *) echo dark > "$root/config/$file" ;;
esac
"$app" save Changed "$file"
"$app" use Original
wait_live "$start"
"$app" use Changed
wait_live "$next"
"$app" diff --json | jq -e '.files == []'
if [[ "$wm" == qtile ]]; then
    "$app" capture
    img=$("$app" catalog | jq -r '.items[] | select(.name=="Changed") | .photo')
    test "$(od -An -tx1 -N8 "$img" | tr -d ' \n')" = 89504e470d0a1a0a
fi
"$app" undo
wait_live "$start"
"$app" diff --json | jq -e '.files == []'
"$app" reset
wait_live "$next"
"$app" diff Changed --json | jq -e '.files == []'
echo "$wm desktop round trip passed"

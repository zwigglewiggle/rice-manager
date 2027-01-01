#!/bin/bash
# Real Quickshell, Waybar, swaybg and the Hyprland parser on a private Sway
# output. Only compositor IPC, logind and the user service manager are stubs.
set -euo pipefail
app=$(realpath "$1")
root=$(mktemp -d)
trap 'rm -rf -- "$root"' EXIT
mkdir -m 700 "$root/run" "$root/bin"
env -i HOME="$root" PATH="$root/bin:/usr/bin:/bin" APP="$app" LANG=C.UTF-8 \
    XDG_RUNTIME_DIR="$root/run" XDG_CONFIG_HOME="$root/.config" \
    XDG_CACHE_HOME="$root/.cache" XDG_DATA_HOME="$root/.local/share" \
    XDG_STATE_HOME="$root/.local/state" XDG_SESSION_TYPE=wayland \
    WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 \
    QT_QPA_PLATFORM=wayland QT_QUICK_BACKEND=software GDK_BACKEND=wayland \
    dbus-run-session -- bash -euo pipefail <<'SESSION'
cd "$HOME"
command -v sway swaymsg grim qs waybar swaybg Hyprland jq
# Arch ships Sway with file capabilities unavailable in an unprivileged
# container. A private plain executable needs none for a headless output.
install -m 0700 /usr/bin/sway "$HOME/bin/sway"
hash -r
trap 'echo "Wayland session check failed at line $LINENO" >&2' ERR
old=$XDG_DATA_HOME/rice
store=$XDG_DATA_HOME/rice-manager
cleanup() {
    local status=$?
    set +e
    if (( status )); then
        ps -C quickshell,qs -o comm=,state=,ppid=,pid=
        timeout 3 qs list --all
        find "$XDG_RUNTIME_DIR/quickshell" -maxdepth 3 -printf "%y %P\n" | head -40
    fi
    timeout 3 qs -c ii kill >/dev/null 2>&1
    for file in "$HOME"/rice-*.service.pid; do
        if test -f "$file"; then systemctl --user stop "$(basename "$file" .pid)"; fi
    done
    if [[ -n ${pid:-} ]]; then kill "$pid" 2>/dev/null; wait "$pid" 2>/dev/null; fi
    if (( status )); then tail -n 40 "$HOME"/*.log; fi
}
trap cleanup EXIT

# Keep all external helpers local. No service is registered on the host.
cat > bin/loginctl <<'STUB'
#!/bin/sh
test "$1" = show-session && test "$4" = LockedHint || exit 1
if test -f "$HOME/locked"; then echo yes; else echo no; fi
STUB
cat > bin/hyprctl <<'STUB'
#!/bin/sh
case "$1" in version|reload|configerrors) exit 0 ;; *) exit 1 ;; esac
STUB
cat > bin/systemd-run <<'STUB'
#!/bin/bash
set -eu
if [[ $1 == --user && $2 == --scope ]]; then
    while [[ $1 != -- ]]; do shift; done
    shift
    [[ $* == 'setsid --fork qs -n -c ii' ]]
    exec "$@" >>"$HOME/managed-qs.log" 2>&1
fi
while [[ $1 != -- ]]; do
    if [[ $1 == --unit ]]; then id=$2; fi
    shift
done
shift
[[ $id =~ ^rice-[0-9a-f]{12}-(wall|bar)\.service$ ]]
case "$1" in /usr/bin/waybar|/usr/bin/swaybg) ;; *) exit 1 ;; esac
setsid "$@" >"$HOME/$id.log" 2>&1 </dev/null &
echo $! >"$HOME/$id.pid"
STUB
cat > bin/systemctl <<'STUB'
#!/bin/bash
set -eu
[[ $1 == --user ]]
[[ $2 == show ]] && exit 0
id=${!#}
[[ $id =~ ^rice-[0-9a-f]{12}-(wall|bar)\.service$ ]]
file="$HOME/$id.pid"
test -f "$file"
pid=$(cat "$file")
# Only the two children from this private runtime directory may be stopped.
[[ $pid =~ ^[0-9]+$ ]]
grep -zFxq "XDG_RUNTIME_DIR=$XDG_RUNTIME_DIR" "/proc/$pid/environ"
case "$2" in
    is-active) exit 0 ;;
    stop) kill "$pid"; rm -f -- "$file" ;;
    *) exit 1 ;;
esac
STUB
chmod 700 bin/*
printf 'font pango:monospace 10\noutput * resolution 1280x720\n' >sway.conf
sway -c "$HOME/sway.conf" >sway.log 2>&1 &
pid=$!
for i in {1..100}; do
    kill -0 "$pid"
    socket=$(find "$XDG_RUNTIME_DIR" -type s -name 'wayland-*' -print -quit)
    SWAYSOCK=$(find "$XDG_RUNTIME_DIR" -type s -name 'sway-ipc*.sock' -print -quit)
    if [[ -n $socket && -n $SWAYSOCK ]] && swaymsg -s "$SWAYSOCK" -t get_version >/dev/null 2>&1; then break; fi
    sleep .1
done
test -n "$socket"
export WAYLAND_DISPLAY=${socket##*/} HYPRLAND_INSTANCE_SIGNATURE=fixture XDG_SESSION_ID=fixture
export SWAYSOCK
first=$(swaymsg -r -t get_outputs | jq -er 'select(length == 1) | .[0].name')

for profile in Original Reload Bar; do
    (
        mkdir -p "$old/profiles/$profile"
        cd "$old/profiles/$profile"
        mkdir -p home/.config/hypr
        echo 'hl.config({general={gaps_out=4}})' >home/.config/hypr/hyprland.lua
        printf '# lock profile %s\n' "$profile" >home/.config/hypr/hyprlock.conf
        if [[ $profile == Bar ]]; then
            echo '{"name":"Bar","stack":{"shell":"modular","bar":"waybar","background":"swaybg","polkit":false}}' >info.json
            echo 'hl.on("hyprland.start", function() hl.exec_cmd("rice-manager start") end)' >>home/.config/hypr/hyprland.lua
            live=home/.local/share/rice/active
            mkdir -p "$live/waybar"
            echo '{"position":"top","height":32,"modules-left":["clock"]}' >"$live/waybar/config.jsonc"
            echo 'window#waybar { background: #195c42; color: white; }' >"$live/waybar/style.css"
            # Solid #123456, 16x16, RGB.
            echo 'iVBORw0KGgoAAAANSUhEUgAAABAAAAAQCAIAAACQkWg2AAAAFklEQVR4nGMQMgkjCTGMahjVMHw1AACtApwBsNnawwAAAABJRU5ErkJggg==' | base64 -d >"$live/wallpaper.png"
        else
            printf '{"name":"%s"}\n' "$profile" >info.json
            mkdir -p home/.config/{quickshell/ii,illogical-impulse} home/.local/state/quickshell/user/generated
            echo '{}' >home/.config/illogical-impulse/config.json
            echo '{}' >home/.local/state/quickshell/user/generated/colors.json
            cat >home/.config/quickshell/ii/shell.qml <<QML
import Quickshell
import Quickshell.Io
ShellRoot {
    IpcHandler {
        target: "fixture"
        function profile(): string { return "$profile" }
    }
}
QML
        fi
        find home info.json -type f -print0 | xargs -0 sha256sum |
            jq -Rn '[inputs | split("  ") | {key:.[1],value:.[0]}] | from_entries' >hashes.json
    )
done
cp -a "$old/profiles/Original/home/." "$HOME"
echo '"Original"' >"$old/current.json"
echo '-- Local displays' >.config/hypr/monitors.lua

wait_shell() {
    for i in {1..40}; do
        if qs -c ii ipc call fixture profile 2>/dev/null | grep -Fq "$1"; then return; fi
        sleep .1
    done
    echo "Quickshell did not load $1" >&2
    return 1
}
pixel() {
    grim -t ppm -g "$1 1x1" - | tail -c 3 | od -An -tx1 | tr -d ' \n'
}
wait_bar() {
    local x y bar wall
    read -r x y < <(swaymsg -r -t get_outputs |
        jq -r --arg name "$1" '.[] | select(.active and .name == $name) | [.rect.x, .rect.y] | @tsv')
    bar="$((x+600)),$((y+12))"
    wall="$((x+600)),$((y+300))"
    for i in {1..40}; do
        if [[ $(pixel "$bar") == 195c42 && $(pixel "$wall") == 123456 ]]; then return; fi
        sleep .1
    done
    echo "Unexpected bar or wallpaper on $1: $(pixel "$bar") $(pixel "$wall")" >&2
    return 1
}
echo 'Checking initial Quickshell IPC and live reload'
qs -n -c ii >qs.log 2>&1 &
first_shell=$!
wait_shell Original
"$APP" migrate
"$APP" use Reload
wait_shell Reload
echo 'Checking the locked-session guard'
touch locked
if "$APP" use Bar >denied.log 2>&1; then echo 'Switch accepted while locked'; exit 1; fi
grep -q 'Unlock the session first' denied.log
rm locked
echo 'Checking the rendered panel and wallpaper'
wait_shell Reload
"$APP" use Bar
wait_bar "$first"
echo 'Adding a second headless output with the panel already running'
swaymsg -q create_output
second=$(swaymsg -r -t get_outputs | jq -er --arg first "$first" '.[] | select(.active and .name != $first) | .name')
wait_bar "$second"
wait_bar "$first"
if kill -0 "$first_shell" 2>/dev/null; then
    echo 'Original Quickshell process still running' >&2
    exit 1
fi
wait "$first_shell" || true
grep -q 'profile Bar' .config/hypr/hyprlock.conf
echo 'Checking the return to Quickshell'
"$APP" undo
wait_shell Reload
grep -q 'profile Reload' .config/hypr/hyprlock.conf
"$APP" reset
wait_shell Original
echo 'Repeating with the Quickshell instance started by the manager'
"$APP" use Bar
wait_bar "$first"
wait_bar "$second"
swaymsg -q output "$second" disable
wait_bar "$first"
"$APP" undo
wait_shell Original
"$APP" check
grep -qx -- '-- Local displays' .config/hypr/monitors.lua
test ! -e "$store/pending.json"
echo "Quickshell reload, lock guard, Waybar, swaybg, undo and reset passed."
SESSION

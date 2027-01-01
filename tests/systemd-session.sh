#!/bin/bash
# CI-only test for a temporary account with a separate user manager. Do not
# install units or import environment variables in the developer's session.
set -euo pipefail
[[ $(id -un) == rice-timer-ci && $HOME == /tmp/rice-timer-ci.* && -O $HOME ]]
[[ $XDG_RUNTIME_DIR == /run/user/"$(id -u)" ]]
cd "$HOME"
app="$HOME/bin/rice manager %test"
service=rice-day-night.service
timer=rice-day-night.timer
test -x "$app"
test ! -e ".config/systemd/user/$timer"
test ! -e .config/theme
mkdir -p .config
# The manager and calendar timer are real. No graphical seat exists in CI.
cat >bin/loginctl <<'STUB'
#!/bin/bash
set -eu
case "$4" in
    Display) echo 42 ;;
    Active) echo yes ;;
    LockedHint)
        if test -f "$HOME/locked"; then
            touch "$HOME/checked-while-locked"
            echo yes
        else
            test "$XDG_SESSION_ID" = 42
            test "$WAYLAND_DISPLAY" = wayland-fixture
            test -z "${RICE_TEST_PRIVATE:-}" || exit 1
            echo no
        fi ;;
    *) exit 1 ;;
esac
STUB
chmod 700 bin/loginctl
systemctl --user show --property=Version
# Use a local hour near noon for the CLI and the service, away from both
# calendar transitions. This leaves the runner's system clock alone.
export TZ="UTC$((10#$(date -u +%H) - 12))"
# Some hosted images set the runner's XDG_RUNTIME_DIR globally
# (actions/runner-images#14649). Keep these settings local to this test user.
systemctl --user show-environment | grep '^XDG_RUNTIME_DIR=' || true
systemctl --user set-environment "PATH=$HOME/bin:/usr/bin:/bin" "TZ=$TZ" \
    "XDG_RUNTIME_DIR=$XDG_RUNTIME_DIR" "DBUS_SESSION_BUS_ADDRESS=$DBUS_SESSION_BUS_ADDRESS"
systemd-run --user --wait --collect --pipe --expand-environment=no -- /bin/sh -ec '
    test "$XDG_RUNTIME_DIR" = "/run/user/$(id -u)"
    systemctl --user show --property=Version
'
trap 'echo "Timer check failed at line $LINENO" >&2; journalctl --user -u "$service" --no-pager -n 40 || true' ERR
for profile in Day Night; do
    echo "$profile" >.config/theme
    "$app" save "$profile" --wm generic theme
done
"$app" use Night
touch locked
"$app" schedule --day Day --night Night
systemctl --user is-active "$timer"
# Wait for the actual OnActiveSec event. No manual service start here.
for i in {1..90}; do
    if test -f checked-while-locked; then break; fi
    sleep .5
done
test -f checked-while-locked
test "$(cat .config/theme)" = Night
systemctl --user show "$service" -p Result --value | grep -qx success
rm locked
export XDG_SESSION_ID=42 WAYLAND_DISPLAY=wayland-fixture RICE_TEST_PRIVATE=private
"$app" session-ready
for i in {1..80}; do
    if [[ $(cat .config/theme) == Day ]]; then break; fi
    sleep .1
done
test "$(cat .config/theme)" = Day
"$app" use Night
systemctl --user start "$service"
test "$(cat .config/theme)" = Night
echo edited >.config/theme
"$app" schedule --day Day --night Night
systemctl --user start "$service"
"$app" schedule --json | jq -e '.status == "local_changes" and .blocked_paths == ["theme"]'
test "$(cat .config/theme)" = edited
"$app" update
systemctl --user start "$service"
test "$(cat .config/theme)" = Day
"$app" schedule-off
test ! -e ".config/systemd/user/$timer"
test ! -e ".config/systemd/user/$service"
"$app" session-ready
"$app" use Night
test "$(cat .config/theme)" = edited
echo 'The user timer fired, respected the lock, caught up and protected local changes.'

# A shell launched by a oneshot timer must outlive the service that started
# it. Use a small IPC stand-in here. The Arch job exercises real Quickshell.
unset RICE_TEST_PRIVATE
export PATH="$HOME/bin:/usr/bin:/bin" HYPRLAND_INSTANCE_SIGNATURE=fixture
"$app" reset
for tool in Hyprland hyprctl hyprlock rofi; do ln -s /usr/bin/true "bin/$tool"; done
cat >bin/qs <<'STUB'
#!/bin/bash
set -eu
case "$*" in
    --version) exit 0 ;;
    "-n -c ii")
        grep -q '\.scope$' "/proc/$$/cgroup"
        echo "$$" > "$HOME/qs.running"
        trap 'rm -f -- "$HOME/qs.running"' EXIT
        for i in {1..300}; do
            if test -f "$HOME/qs.stop"; then exit 0; fi
            sleep .1
        done
        exit 1 ;;
    "-c ii ipc show") test -s "$HOME/qs.running" && kill -0 "$(cat "$HOME/qs.running")" ;;
    "-c ii kill") touch "$HOME/qs.stop" ;;
    "-c ii list --json")
        if test -f "$HOME/qs.running"; then echo '[{}]'; else echo '[]'; fi ;;
    *) exit 99 ;;
esac
STUB
chmod 700 bin/qs
old="$HOME/.local/share/rice"
for name in Shell Bar; do
    (
        mkdir -p "$old/profiles/$name"
        cd "$old/profiles/$name"
        mkdir -p home/.config/hypr
        echo '-- rice-manager start' >home/.config/hypr/hyprland.lua
        if test "$name" = Shell; then
            echo '{"name":"Shell"}' >info.json
            mkdir -p home/.config/{quickshell/ii,illogical-impulse} home/.local/state/quickshell/user/generated
            echo '// Fixture' >home/.config/quickshell/ii/shell.qml
            echo '{}' >home/.config/illogical-impulse/config.json
            echo '{}' >home/.local/state/quickshell/user/generated/colors.json
        else
            echo '{"name":"Bar","stack":{"shell":"modular","polkit":false}}' >info.json
        fi
        find home info.json -type f -print0 | xargs -0 sha256sum |
            jq -Rn '[inputs | split("  ") | {key:.[1],value:.[0]}] | from_entries' >hashes.json
    )
done
cp -a "$old/profiles/Bar/home/." "$HOME"
echo '"Bar"' >"$old/current.json"
"$app" migrate
"$app" schedule --day Shell --night Bar
systemctl --user start "$service"
systemctl --user show "$service" -p ActiveState --value | grep -qx inactive
qs -c ii ipc show
"$app" undo
test ! -e "$HOME/qs.running"
"$app" schedule-off
echo 'The shell scope survived the timer service and closed on undo.'

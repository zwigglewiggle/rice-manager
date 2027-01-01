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
systemctl --user set-environment "PATH=$HOME/bin:/usr/bin:/bin" "TZ=$TZ"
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

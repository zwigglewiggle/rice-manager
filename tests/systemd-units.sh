#!/bin/bash
# Verify systemd's parser without installing or enabling a real timer.
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
export HOME=$tmp PATH="$tmp/bin:/usr/bin:/bin"
export XDG_CONFIG_HOME="$tmp/config with %percent" XDG_DATA_HOME="$tmp/data"
export XDG_RUNTIME_DIR="$tmp/run" XDG_CACHE_HOME="$tmp/cache"
unset DBUS_SESSION_BUS_ADDRESS
mkdir -p "$tmp/bin" "$tmp/run" "$XDG_CONFIG_HOME"
chmod 700 "$tmp/run"
printf '#!/bin/sh\nexit 0\n' > "$tmp/bin/systemctl"
chmod 700 "$tmp/bin/systemctl"
app="$tmp/bin/rice manager"
cp "$1" "$app"
for profile in Day Night; do
    echo "$profile" > "$XDG_CONFIG_HOME/theme"
    "$app" save "$profile" --wm generic theme
done
"$app" schedule --day Day --night Night --day-at 06:35 --night-at 22:10
cd "$XDG_CONFIG_HOME/systemd/user"
grep -q 'config with %%percent' rice-day-night.service
systemd-analyze --user verify --generators=no --man=no "$PWD/rice-day-night.timer" "$PWD/rice-day-night.service"
"$app" schedule-off
test ! -e rice-day-night.service && test ! -e rice-day-night.timer
echo "systemd verified the timer and service."

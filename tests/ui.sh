#!/bin/bash
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export HOME=$tmp XDG_CONFIG_HOME=$tmp/config XDG_DATA_HOME=$tmp/data XDG_RUNTIME_DIR=$tmp/run XDG_CACHE_HOME=$tmp/cache
export QT_QPA_PLATFORM=offscreen
unset RICE_TAB RICE_RENDER
mkdir -p "$tmp/bin" "$tmp/share/rice-manager" "$tmp/run" "$tmp/config/example"
chmod 700 "$tmp/run"
cp -r community "$tmp/share/rice-manager/"
cp "$1" "$tmp/bin/rice-manager"
cp "$2" "$tmp/bin/rice-ui-test"
for name in Dark Light; do
    echo "$name" >"$tmp/config/example/theme"
    "$tmp/bin/rice-manager" save "$name" --wm generic example/
done
"$tmp/bin/rice-manager" use Light
echo mint > "$tmp/config/accent"
"$tmp/bin/rice-manager" save Tint --overlay accent
echo blue > "$tmp/config/accent"
timeout 30 "$tmp/bin/rice-ui-test"

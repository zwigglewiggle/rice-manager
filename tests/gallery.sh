#!/bin/sh
# Smoke-test the CLI, Qt gallery and two profiles without touching a session.
set -eu
sandbox=$(mktemp -d)
trap 'rm -rf "$sandbox"' EXIT
export HOME="$sandbox"
export XDG_CONFIG_HOME="$HOME/config" XDG_DATA_HOME="$HOME/data"
export XDG_RUNTIME_DIR="$HOME/runtime" XDG_CACHE_HOME="$HOME/cache"
export QT_QPA_PLATFORM=offscreen RICE_RENDER="$HOME/gallery.png"
mkdir -p "$XDG_CONFIG_HOME/example" "$XDG_RUNTIME_DIR" "$HOME/bin"
chmod 700 "$XDG_RUNTIME_DIR"
cp "$1" "$HOME/bin/rice-manager"
cp "$2" "$HOME/bin/rice-gallery"
export PATH="$HOME/bin:$PATH"

theme="$XDG_CONFIG_HOME/example/theme"
lock="$XDG_CONFIG_HOME/example/lock"
for name in Dark Light; do
    echo "$name" > "$theme"
    echo "$name lock" > "$lock"
    rice-manager save "$name" --wm generic -- example/theme example/lock
done
rice-manager check Dark
rice-manager favorite Dark
rice-manager plan Dark
test "$(cat "$theme")" = Light
rice-manager use Dark
test "$(cat "$theme")" = Dark
test "$(cat "$lock")" = 'Dark lock'
timeout 15 rice-manager menu Dark
test -s "$RICE_RENDER"
rice-manager save Snapshot --wm generic --preview "$RICE_RENDER" example/theme
rice-manager check Snapshot
export RICE_RENDER="$HOME/preview.png"
timeout 15 rice-manager menu Snapshot
test -s "$RICE_RENDER"
rice-manager undo
test "$(cat "$theme")" = Light
test "$(cat "$lock")" = 'Light lock'
echo 'Gallery, preview and profile round trip passed'
rice-manager export Dark "$HOME/portable"
rice-manager inspect "$HOME/portable"
rice-manager import "$HOME/portable" --name "Imported Dark"
test "$(cat "$theme")" = Light
rice-manager use "Imported Dark"
test "$(cat "$theme")" = Dark
test "$(cat "$lock")" = 'Dark lock'
rice-manager reset
test "$(cat "$theme")" = Light
echo 'Portable bundle smoke test passed'

#!/bin/bash
# Render the actual gallery using only redistributable repository examples.
set -euo pipefail
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
export HOME="$stage/home" XDG_CONFIG_HOME="$stage/config" XDG_DATA_HOME="$stage/data"
export XDG_RUNTIME_DIR="$stage/run" XDG_CACHE_HOME="$stage/cache" QT_QPA_PLATFORM=offscreen
export LANG=C.UTF-8
mkdir -p "$stage/bin" "$stage/share/rice-manager" "$HOME" "$XDG_RUNTIME_DIR" "$3"
chmod 700 "$XDG_RUNTIME_DIR"
cp "$1" "$stage/bin/rice-manager"
cp "$2" "$stage/bin/rice-gallery"
cp -r community "$stage/share/rice-manager/"
app="$stage/bin/rice-manager"
render() { RICE_RENDER="$3" RICE_LANG="$1" RICE_SIZE="$2" timeout 20 "$app" menu "Tidal Glass"; test -s "$3"; }
render en 960x620 "$3/welcome.png"
RICE_TAB=community render de 900x580 "$3/community.png"
for item in community/*/; do "$app" import "$item"; done
"$app" use "Copper Grove"
"$app" favorite "Tidal Glass"
render en 1060x690 "$3/gallery.png"
render de 720x470 "$3/compact.png"

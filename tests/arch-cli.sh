#!/bin/bash
set -euo pipefail
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
bsdtar -xf "$1" -C "$stage"
grep -Fxq 'depend = libgcc' "$stage/.PKGINFO"
app="$stage/usr/bin/rice-manager"
test -f "$stage/usr/share/licenses/rice-manager-cli/LICENSE"
test ! -e "$stage/usr/bin/rice-gallery"
test "$("$app" --version)" = "rice-manager $(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)"
export HOME=$stage XDG_CONFIG_HOME=$stage/config XDG_DATA_HOME=$stage/data
"$app" community | grep -q 'Tidal Glass'
"$app" import "$stage/usr/share/rice-manager/community/tidal"
"$app" use "Tidal Glass"
test -s "$XDG_CONFIG_HOME/kitty/current-theme.conf"
"$app" reset
test ! -e "$XDG_CONFIG_HOME/kitty/current-theme.conf"
echo "CLI-only package passed"

#!/bin/sh
# Run from the repository root with a package from packaging/arch.
set -eu
test "$#" -eq 1
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
bsdtar -xf "$1" -C "$stage"
grep -Fxq 'depend = libgcc' "$stage/.PKGINFO"
grep -Fxq 'depend = libstdc++' "$stage/.PKGINFO"
app="$stage/usr/bin/rice-manager"
test -f "$stage/usr/share/licenses/rice-manager/LICENSE"
desktop-file-validate "$stage/usr/share/applications/rice-manager.desktop"
test "$("$app" --version)" = "rice-manager $(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)"
test -f "$stage/usr/share/rice-manager/rice.vim"
test -f "$stage/usr/share/rice-manager/community/tidal/rice.toml"
HOME="$stage" XDG_DATA_HOME="$stage/data" "$app" community | grep -q 'Tidal Glass'
sh tests/gallery.sh "$app" "$stage/usr/bin/rice-gallery"

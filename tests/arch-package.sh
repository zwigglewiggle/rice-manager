#!/bin/sh
# Run from the repository root with a package from packaging/arch.
set -eu
test "$#" -eq 1
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
bsdtar -xf "$1" -C "$stage"
app="$stage/usr/bin/rice-manager"
test -f "$stage/usr/share/licenses/rice-manager/LICENSE"
desktop-file-validate "$stage/usr/share/applications/rice-manager.desktop"
test "$("$app" --version)" = "rice-manager $(sed -n 's/^pkgver=//p' packaging/arch/PKGBUILD)"
sh tests/gallery.sh "$app" "$stage/usr/bin/rice-gallery"

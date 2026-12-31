#!/bin/bash
# Prepare a reproducible source tarball and AUR recipes. No uploads.
set -euo pipefail
export LC_ALL=C
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+(-(beta|rc)\.[0-9]+)?$ ]]
pkgver=${version/-rc./rc}
pkgver=${pkgver/-beta./beta}
grep -qx "pkgver=$pkgver" packaging/arch/PKGBUILD
out=$(realpath -m "${1:-build/release}")
mkdir -p "$out"
name="rice-manager-$version"
archive="$name.tar.gz"
files=(Cargo.toml Cargo.lock CMakeLists.txt .clang-format README.md CONTRIBUTING.md LICENSE SECURITY.md src gui integrations community tests packaging/arch/PKGBUILD packaging/rice-manager.desktop packaging/release.sh packaging/aur docs)
tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@${SOURCE_DATE_EPOCH:-0}" --mode='u+rwX,go+rX,go-w' \
    --transform="s,^,$name/," -cf - "${files[@]}" |gzip -n -9 > "$out/$archive"
hash=$(sha256sum "$out/$archive" |cut -d' ' -f1)
for variant in '' -cli; do
    dir="$out/aur/rice-manager$variant"
    mkdir -p "$dir"
    sed -e "s/@VERSION@/$version/g" -e "s/@PKGVER@/$pkgver/g" -e "s/@SHA256@/$hash/g" \
        "packaging/aur/PKGBUILD$variant.in" > "$dir/PKGBUILD"
    (cd "$dir" && makepkg --printsrcinfo >.SRCINFO)
done
(
    cd "$out"
    tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@${SOURCE_DATE_EPOCH:-0}" -cf - \
        aur/rice-manager/{PKGBUILD,.SRCINFO} aur/rice-manager-cli/{PKGBUILD,.SRCINFO} |gzip -n > "$name-aur.tar.gz"
    sha256sum "$archive" "$name-aur.tar.gz" > SHA256SUMS
    sha256sum -c SHA256SUMS
)

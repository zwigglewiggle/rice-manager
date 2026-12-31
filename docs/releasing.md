# Release checklist

Build and review release candidates before tagging a stable version. The
local checkout recipe is in `packaging/arch/PKGBUILD`. A generated recipe
is suitable for testing an upstream release archive. The project does not
assume an AUR entry exists.

1. Check the version in Cargo.toml, Cargo.lock, the local PKGBUILD and the
   README. A Cargo version like `0.3.0-beta.1` maps to `0.3.0beta1` in pacman.
2. Run the tests from [CONTRIBUTING](../CONTRIBUTING.md). Check a fresh
   Arch user, the official package build, both headless IPC jobs, interrupted
   recovery, a trusted legacy migration and a manual desktop login.
3. Build the release on Arch in a clean checkout. Use a regular user.

```sh
bash packaging/release.sh
(cd build/release && sha256sum -c SHA256SUMS)
for variant in rice-manager rice-manager-cli; do
  (cd "build/release/aur/$variant" && SRCDEST="$PWD/../.." makepkg --cleanbuild --clean)
done
bash tests/arch-cli.sh build/release/aur/rice-manager-cli/rice-manager-cli-[0-9]*.pkg.tar.zst
sh tests/arch-package.sh build/release/aur/rice-manager/rice-manager-[0-9]*.pkg.tar.zst
```

The script generates a deterministic source archive, SHA-256 checksums
and a separate archive with PKGBUILD and .SRCINFO for both variants.
Inspect the recipes, run a clean-chroot build and verify that the tag matches
the reviewed source. The manual GitHub **Prepare release** workflow runs
on a matching version tag and creates a draft. Review build logs and
checksums before publishing.

4. Verify the downloadable source against the published checksum. Check for
   existing packages and ownership before submitting to the AUR. Follow the
   [Arch submission guidelines](https://wiki.archlinux.org/title/AUR_submission_guidelines).
   Submit just the reviewed PKGBUILD and .SRCINFO through the maintainer's
   authenticated AUR account. Keep any credentials outside the repository.
   The GitHub workflow does not push to the AUR.

#!/usr/bin/env bash
# Packages a built Chirpy for Linux: a portable tarball, a .deb and a .rpm
# (nfpm), and an AppImage (appimagetool), all in OUT. The tarball and the
# AppImage carry the names the updater looks for (vendor/ff-update's
# release.rs): chirpy-vX.Y.Z-<arch>-unknown-linux-gnu.tar.gz, holding a
# folder of the same name, and chirpy-X.Y.Z-<arch>.AppImage.
#
#   packaging/linux/package.sh BINARY VERSION ARCH OUT
#
# ARCH is x86_64 or aarch64. Run from the repository root with nfpm and
# appimagetool on PATH. The AppImage carries no libraries of its own: like
# the packages, it uses the system's sound, Vulkan (or EGL) and window system.
set -euo pipefail

binary=$1 version=$2 arch=$3 out=$4
case "$arch" in
  x86_64) deb_arch=amd64 ;;
  aarch64) deb_arch=arm64 ;;
  *) echo "unknown architecture: $arch" >&2; exit 1 ;;
esac
tag="v$version"
mkdir -p "$out"
out=$(cd "$out" && pwd)
binary=$(cd "$(dirname "$binary")" && pwd)/$(basename "$binary")

# Portable tarball, with the per-user installer beside the launcher entry
# and the icon it installs: ./packaging/install-user.sh ./chirpy
name="chirpy-$tag-$arch-unknown-linux-gnu"
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
mkdir -p "$stage/$name/packaging"
install -m755 "$binary" "$stage/$name/chirpy"
cp README.md LICENSE THIRD-PARTY-NOTICES.md "$stage/$name/"
cp -r packaging/applications packaging/icons "$stage/$name/packaging/"
install -m755 packaging/install-user.sh "$stage/$name/packaging/"
tar -C "$stage" -czf "$out/$name.tar.gz" "$name"

# .deb and .rpm.
install -Dm755 "$binary" target/package/chirpy
for packager in deb rpm; do
  ARCH=$deb_arch VERSION=$version \
    nfpm package --config packaging/linux/nfpm.yaml --packager "$packager" --target "$out/"
done
# nfpm writes a prerelease's hyphen as a tilde (0.1.0~beta.1), so packages
# sort before the final release.
pkg_version=${version//-/\~}
mv "$out/chirpy_${pkg_version}_${deb_arch}.deb" "$out/$name.deb"
mv "$out"/chirpy-"$pkg_version"-1.*.rpm "$out/$name.rpm"

# AppImage.
app="$stage/Chirpy.AppDir"
mkdir -p "$app/usr/bin" "$app/usr/share/applications" "$app/usr/share/icons/hicolor/scalable/apps"
install -m755 "$binary" "$app/usr/bin/chirpy"
cp packaging/applications/chirpy.desktop "$app/usr/share/applications/"
cp packaging/applications/chirpy.desktop "$app/"
cp packaging/icons/chirpy.svg "$app/usr/share/icons/hicolor/scalable/apps/"
cp packaging/icons/chirpy.svg "$app/chirpy.svg"
cat > "$app/AppRun" <<'RUN'
#!/bin/sh
here=$(dirname "$(readlink -f "$0")")
exec "$here/usr/bin/chirpy" "$@"
RUN
chmod 755 "$app/AppRun"
ARCH=$arch appimagetool --no-appstream "$app" "$out/chirpy-$version-$arch.AppImage"

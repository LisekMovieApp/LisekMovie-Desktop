#!/usr/bin/env bash
# Builds the Linux packages from a release build:
#   dist/lisekmovie-<version>-linux-<arch>.AppImage
#   dist/lisekmovie_<version>_<debarch>.deb
#   dist/lisekmovie-<version>-linux-<arch>.tar.gz   (portable folder)
#
# Every package carries libmpv (third_party/libmpv/linux-<arch>/lib/libmpv.so.2,
# from scripts/fetch-libmpv-unix.sh) in lib/ next to the executable, where the
# player looks first, so nothing has to be installed by the user.
#
# lib/ also carries the keyboard libraries winit opens for the window
# (libxkbcommon, libxkbcommon-x11, libxcb-xkb; MIT). Many desktops lack
# libxkbcommon-x11; the app loads these copies only when the system has none
# (apps/desktop/src/system_libs.rs). They come from the build distro's
# packages (Ubuntu 20.04 in CI, so glibc 2.31), fetched with `apt-get download`.
#
# Usage: scripts/package-linux.sh <rust-target> <arch>
#   arch: x86_64 | aarch64
#   APPIMAGETOOL=/path/to/appimagetool   (else the AppImage is skipped)
#   NO_LIBMPV=1   package without libmpv (local tests only; playback then
#                 needs a system libmpv)
#   KEYBOARD_LIBS_DIR=/dir   take the keyboard libraries from this folder
#                 instead of downloading the distro packages
set -euo pipefail

target="$1"
arch="$2"
root="$(cd "$(dirname "$0")/.." && pwd)"
version="$(grep -m1 '^version = ' "$root/Cargo.toml" | cut -d'"' -f2)"
exe="$root/target/$target/release/lisekmovie"
mpv="$root/third_party/libmpv/linux-$arch/lib/libmpv.so.2"
dist="$root/dist"
app_id="app.lisekmovie.LisekMovie"

[ -x "$exe" ] || { echo "missing $exe" >&2; exit 1; }
if [ "${NO_LIBMPV:-}" != 1 ] && [ ! -f "$mpv" ]; then
  echo "missing $mpv (run scripts/fetch-libmpv-unix.sh linux-$arch)" >&2
  exit 1
fi
mkdir -p "$dist"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# ---- keyboard libraries ----------------------------------------------------------
keyboard_libs="libxkbcommon.so.0 libxcb-xkb.so.1 libxkbcommon-x11.so.0"
keyboard_dir="${KEYBOARD_LIBS_DIR:-}"
if [ -z "$keyboard_dir" ]; then
  keyboard_dir="$work/keyboard"
  mkdir -p "$keyboard_dir/debs" "$keyboard_dir/root"
  (cd "$keyboard_dir/debs" && apt-get download libxkbcommon0 libxkbcommon-x11-0 libxcb-xkb1)
  for deb in "$keyboard_dir"/debs/*.deb; do dpkg-deb -x "$deb" "$keyboard_dir/root"; done
  for lib in $keyboard_libs; do
    found="$(find "$keyboard_dir/root" -name "$lib" | head -1)"
    [ -n "$found" ] || { echo "missing $lib in the downloaded packages" >&2; exit 1; }
    cp -L "$found" "$keyboard_dir/$lib"
  done
  for pkg in libxkbcommon0 libxkbcommon-x11-0 libxcb-xkb1; do
    cp "$keyboard_dir/root/usr/share/doc/$pkg/copyright" "$keyboard_dir/$pkg.copyright"
  done
fi
for lib in $keyboard_libs; do
  [ -f "$keyboard_dir/$lib" ] || { echo "missing $keyboard_dir/$lib" >&2; exit 1; }
done

# Fills a folder laid out as <dir>/lisekmovie, <dir>/lib/libmpv.so.2, the
# keyboard libraries, licences.
stage_app() {
  local dir="$1"
  mkdir -p "$dir/lib"
  install -m755 "$exe" "$dir/lisekmovie"
  strip --strip-unneeded "$dir/lisekmovie" 2>/dev/null || true
  if [ -f "$mpv" ]; then
    install -m644 "$mpv" "$dir/lib/libmpv.so.2"
  fi
  for lib in $keyboard_libs; do
    install -m644 "$keyboard_dir/$lib" "$dir/lib/$lib"
  done
  for copyright in "$keyboard_dir"/*.copyright; do
    [ -f "$copyright" ] && install -m644 "$copyright" "$dir/lib/"
  done
  install -m644 "$root/LICENSE" "$dir/LICENSE"
  install -m644 "$root/THIRD_PARTY_LICENSES.md" "$dir/THIRD_PARTY_LICENSES.md"
}

# ---- portable tar.gz -----------------------------------------------------------
name="lisekmovie-$version-linux-$arch"
stage_app "$work/$name"
tar -czf "$dist/$name.tar.gz" -C "$work" "$name"

# ---- .deb ----------------------------------------------------------------------
case "$arch" in
  x86_64) debarch=amd64 ;;
  aarch64) debarch=arm64 ;;
  *) echo "unknown arch $arch" >&2; exit 1 ;;
esac
deb="$work/deb"
stage_app "$deb/opt/lisekmovie"
mkdir -p "$deb/usr/bin" "$deb/usr/share/applications" \
  "$deb/usr/share/icons/hicolor/512x512/apps" "$deb/usr/share/icons/hicolor/192x192/apps" \
  "$deb/usr/share/doc/lisekmovie" "$deb/DEBIAN"
ln -s /opt/lisekmovie/lisekmovie "$deb/usr/bin/lisekmovie"
install -m644 "$root/packaging/linux/$app_id.desktop" "$deb/usr/share/applications/"
install -m644 "$root/assets/icons/app/icon-512.png" "$deb/usr/share/icons/hicolor/512x512/apps/$app_id.png"
install -m644 "$root/assets/icons/app/icon-192.png" "$deb/usr/share/icons/hicolor/192x192/apps/$app_id.png"
install -m644 "$root/LICENSE" "$deb/usr/share/doc/lisekmovie/copyright"
size="$(du -sk "$deb" | cut -f1)"
# Debian orders 0.1.0~m5 before 0.1.0, as it should.
debversion="$(printf '%s' "$version" | tr '-' '~')"
# Only libraries every desktop has; libmpv and its codecs are inside.
cat > "$deb/DEBIAN/control" <<CONTROL
Package: lisekmovie
Version: $debversion
Section: video
Priority: optional
Architecture: $debarch
Installed-Size: $size
Depends: libc6 (>= 2.31), libasound2 | libasound2t64, libfontconfig1, libxkbcommon0, libxkbcommon-x11-0
Recommends: libpulse0, libvulkan1, libgl1
Maintainer: LisekMovie <noreply@lisekmovie.app>
Homepage: https://github.com/LisekMovieApp/lisekmovie-desktop
Description: Desktop client for LisekMovie media servers
 Browse and play the films, series and music of a self-hosted LisekMovie
 server. Playback uses a bundled LGPL libmpv.
CONTROL
dpkg-deb --root-owner-group --build "$deb" "$dist/lisekmovie_${version}_$debarch.deb" >/dev/null

# ---- AppImage ------------------------------------------------------------------
if [ -n "${APPIMAGETOOL:-}" ]; then
  appdir="$work/LisekMovie.AppDir"
  stage_app "$appdir/usr/bin"
  install -m644 "$root/packaging/linux/$app_id.desktop" "$appdir/$app_id.desktop"
  install -m644 "$root/assets/icons/app/icon-512.png" "$appdir/$app_id.png"
  cat > "$appdir/AppRun" <<'APPRUN'
#!/bin/sh
here="$(dirname "$(readlink -f "$0")")"
exec "$here/usr/bin/lisekmovie" "$@"
APPRUN
  chmod +x "$appdir/AppRun"
  ARCH="$arch" "$APPIMAGETOOL" --no-appstream "$appdir" "$dist/$name.AppImage"
else
  echo "APPIMAGETOOL not set: AppImage skipped" >&2
fi

(cd "$dist" && for f in "$name.tar.gz" "lisekmovie_${version}_$debarch.deb" "$name.AppImage"; do
  [ -f "$f" ] && (sha256sum "$f" > "$f.sha256")
done; ls -l)

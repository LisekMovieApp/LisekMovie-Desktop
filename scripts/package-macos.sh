#!/usr/bin/env bash
# Builds dist/lisekmovie-<version>-macos-<arch>.dmg: LisekMovie.app with the
# LGPL libmpv in Contents/Frameworks (where the player looks), ad-hoc signed.
# Without a Developer ID the first start needs right-click > Open (README).
#
# Usage: scripts/package-macos.sh <rust-target> <arch>
#   arch: x86_64 | aarch64
#   CODESIGN_IDENTITY="Developer ID Application: …"   (optional; secrets only)
set -euo pipefail

target="$1"
arch="$2"
root="$(cd "$(dirname "$0")/.." && pwd)"
version="$(grep -m1 '^version = ' "$root/Cargo.toml" | cut -d'"' -f2)"
exe="$root/target/$target/release/lisekmovie"
mpv="$root/third_party/libmpv/macos-$arch/lib/libmpv.2.dylib"
for f in "$exe" "$mpv"; do [ -f "$f" ] || { echo "missing $f" >&2; exit 1; }; done

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
app="$work/LisekMovie.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Frameworks" "$app/Contents/Resources"
install -m755 "$exe" "$app/Contents/MacOS/lisekmovie"
install -m644 "$mpv" "$app/Contents/Frameworks/libmpv.2.dylib"
sed "s/@VERSION@/${version%%-*}/g" "$root/packaging/macos/Info.plist" > "$app/Contents/Info.plist"
cp "$root/LICENSE" "$root/THIRD_PARTY_LICENSES.md" "$app/Contents/Resources/"

# Icon set from the 512 px PNG.
iconset="$work/LisekMovie.iconset"
mkdir -p "$iconset"
for size in 16 32 128 256 512; do
  sips -z $size $size "$root/assets/icons/app/icon-512.png" --out "$iconset/icon_${size}x${size}.png" >/dev/null
  double=$((size * 2))
  [ $double -le 512 ] && sips -z $double $double "$root/assets/icons/app/icon-512.png" \
    --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/LisekMovie.icns"

# Sign inside out: the library, then the bundle.
identity="${CODESIGN_IDENTITY:--}"
codesign --force --timestamp=none --sign "$identity" "$app/Contents/Frameworks/libmpv.2.dylib"
codesign --force --timestamp=none --options runtime --sign "$identity" "$app"
codesign --verify --deep --strict "$app"

# The bundled player must load (exit 2 = libmpv unavailable).
"$app/Contents/MacOS/lisekmovie" --check-player

mkdir -p "$root/dist"
dmg="$root/dist/lisekmovie-$version-macos-$arch.dmg"
rm -f "$dmg"
mkdir "$work/dmg"
mv "$app" "$work/dmg/"
ln -s /Applications "$work/dmg/Applications"
hdiutil create -volname "LisekMovie" -srcfolder "$work/dmg" -ov -format UDZO "$dmg"
shasum -a 256 "$dmg" | sed "s|$root/dist/||" > "$dmg.sha256"
echo "Packaged $dmg"

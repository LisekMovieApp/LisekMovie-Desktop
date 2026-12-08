#!/usr/bin/env bash
# Downloads the LGPL libmpv built by build-libmpv.yml from the project's
# mirror release and checks it against the SHA-256 pinned in
# scripts/libmpv-unix-pins.json ("outputs"). Unpacks it into
# third_party/libmpv/<platform>/ (libmpv.so.2 or libmpv.2.dylib, licences).
#
# Usage: scripts/fetch-libmpv-unix.sh <platform>
#   platform: linux-x86_64 | linux-aarch64 | macos-x86_64 | macos-aarch64
# Needs: gh (authenticated, e.g. GH_TOKEN in CI) or curl, jq, tar, sha256sum/shasum.
set -euo pipefail

platform="$1"
root="$(cd "$(dirname "$0")/.." && pwd)"
pins="$root/scripts/libmpv-unix-pins.json"
tag="$(jq -r .mirror_tag "$pins")"
expected="$(jq -r --arg p "$platform" '.outputs[$p] // empty' "$pins")"
if [ -z "$expected" ]; then
  echo "error: no pinned hash for libmpv-$platform in $pins (\"outputs\")." >&2
  echo "Run the 'Build libmpv' workflow and copy its SHA256SUMS into the pins file." >&2
  exit 1
fi

file="libmpv-$platform.tar.xz"
cache="$root/third_party/cache"
mkdir -p "$cache"
if [ ! -f "$cache/$file" ]; then
  repo="${GITHUB_REPOSITORY:-LisekMovieApp/lisekmovie-desktop}"
  if command -v gh >/dev/null && gh release download "$tag" -R "$repo" -p "$file" -D "$cache" --clobber; then
    :
  else
    curl -fL --retry 3 -o "$cache/$file" "https://github.com/$repo/releases/download/$tag/$file"
  fi
fi

actual="$( (sha256sum "$cache/$file" 2>/dev/null || shasum -a 256 "$cache/$file") | cut -d' ' -f1)"
if [ "$actual" != "$expected" ]; then
  echo "error: $file has SHA-256 $actual, pinned $expected" >&2
  rm -f "$cache/$file"
  exit 1
fi

dest="$root/third_party/libmpv"
mkdir -p "$dest"
rm -rf "${dest:?}/$platform"
tar -xJf "$cache/$file" -C "$dest"
# The archive holds one folder, libmpv-<platform>/.
mv "$dest/libmpv-$platform" "$dest/$platform"
ls -l "$dest/$platform"

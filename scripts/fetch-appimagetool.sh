#!/usr/bin/env bash
# Downloads the pinned appimagetool for <arch> to third_party/tools/ and
# prints its path. Pin mode (sha256 null in scripts/packaging-pins.json):
# prints the hash to copy into the pins file and fails.
set -euo pipefail
arch="$1"
root="$(cd "$(dirname "$0")/.." && pwd)"
pins="$root/scripts/packaging-pins.json"
url="$(jq -r .appimagetool.url "$pins" | sed "s/{arch}/$arch/")"
expected="$(jq -r --arg a "$arch" '.appimagetool.sha256[$a] // empty' "$pins")"
dir="$root/third_party/tools"
tool="$dir/appimagetool-$arch.AppImage"
mkdir -p "$dir"
[ -f "$tool" ] || curl -fsSL --retry 3 -o "$tool" "$url"
actual="$(sha256sum "$tool" | cut -d' ' -f1)"
if [ -z "$expected" ]; then
  echo "PIN appimagetool $arch sha256 $actual" >&2
  exit 1
fi
if [ "$actual" != "$expected" ]; then
  echo "error: appimagetool-$arch has SHA-256 $actual, pinned $expected" >&2
  rm -f "$tool"
  exit 1
fi
chmod +x "$tool"
echo "$tool"

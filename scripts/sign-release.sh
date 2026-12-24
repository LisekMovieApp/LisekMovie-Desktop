#!/usr/bin/env bash
# Signs a release on the owner's computer (docs/RELEASE_SIGNING.md, variant A).
#
#   scripts/sign-release.sh v0.5.0 ~/keys/lisek-main.key [SHA256SUMS]
#
# Same steps as sign-release.ps1. Needs minisign; gh is optional: without it,
# pass the SHA256SUMS downloaded in the browser as the third argument.
set -euo pipefail

tag="${1:-}" key="${2:-}" file="${3:-}"
repo="${LISEK_RELEASE_REPO:-LisekMovieApp/LisekMovie-Desktop}"
root="$(cd "$(dirname "$0")/.." && pwd)"
die() { echo "$*" >&2; exit 1; }

[ -n "$tag" ] && [ -n "$key" ] || die "Usage: $0 <tag> <private key> [SHA256SUMS]"
[[ "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$ ]] || die "Unexpected tag: $tag"
[ -f "$key" ] || die "Key file not found: $key"
key="$(cd "$(dirname "$key")" && pwd -P)/$(basename "$key")"
case "$key" in "$(cd "$root" && pwd -P)"/*) die "The private key lies inside the repository folder. Move it elsewhere first." ;; esac
command -v minisign >/dev/null || die "minisign not found. Install it first (docs/RELEASE_SIGNING.md)."

work="$(mktemp -d)"
sums="$work/SHA256SUMS"
if [ -n "$file" ]; then
  cp "$file" "$sums"
elif command -v gh >/dev/null; then
  gh release download "$tag" --repo "$repo" --pattern SHA256SUMS --dir "$work"
else
  die "Without gh, download SHA256SUMS of $tag in the browser and pass it as the third argument."
fi

# The version in the file names ties the signature to this release.
version="${tag#v}"
[ -s "$sums" ] || die "SHA256SUMS is empty."
if grep -vE "^[0-9a-f]{64} [ *]lisekmovie[-_]${version//./\\.}[-_]" "$sums"; then
  die "SHA256SUMS has lines that do not belong to $version (see above)."
fi
echo "Signing these sums:"
sed 's/^/  /' "$sums"
minisign -S -s "$key" -m "$sums" -x "$sums.minisig" -t "LisekMovie Desktop $tag"

trusted=""
for name in main.pub spare.pub; do
  if minisign -V -q -p "$root/assets/update-keys/$name" -m "$sums" -x "$sums.minisig" 2>/dev/null; then
    trusted=1
    echo "The signature matches $name."
  fi
done
[ -n "$trusted" ] || die "The signature matches neither key in assets/update-keys: installed apps would refuse it."

if [ -z "$file" ]; then
  gh release upload "$tag" "$sums.minisig" --repo "$repo"
  echo "Uploaded. Now open the draft on GitHub and press Publish release."
else
  echo "Add this file to the draft release on GitHub, then press Publish release:"
  echo "  $sums.minisig"
fi

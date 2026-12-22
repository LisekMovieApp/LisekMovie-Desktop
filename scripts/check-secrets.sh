#!/usr/bin/env bash
# Fails when a private key is in the repository: in a tracked file or, in a full
# clone, anywhere in the history of the current branch (a key removed by a later
# commit is still public). Prints only where it is, never the key.
#
#   scripts/check-secrets.sh              check this repository
#   scripts/check-secrets.sh --self-test  check that it finds planted keys
#
# The same file is in the Desktop, Android and iOS repositories.
set -euo pipefail

# The one-character classes keep this file from matching itself.
patterns=(
  'encrypted secre[t] key'                                # minisign and rsign key files
  '(^|[^A-Za-z0-9+/])RW(RTY0I[y]|QAAEI[y])[A-Za-z0-9+/]{40}' # the same without the comment line
  '(^|[^A-Za-z0-9+/])U0(xTY0I[y]|wAAEI[y])[A-Za-z0-9+/]{40}' # the same of minisign 2 (SLH-DSA)
  '-----BEGI[N] [A-Z ]*PRIVATE KEY'                       # PEM, OpenSSH and PGP
  'gh[pousr]_[A-Za-z0-9]{36}'                             # GitHub tokens
  'github_pa[t]_[A-Za-z0-9_]{50}'
)
names='(^|/)(keys|klucze)/|\.(key|sec|p12|pfx|jks|keystore|mobileprovision)$'
regex="$(IFS='|'; echo "${patterns[*]}")"

# Prints one line for each finding.
findings() {
  git ls-files | grep -E "$names" | sed 's/^/key file: /' || true
  git grep -laE -e "$regex" -- . | sed 's/^/private key in: /' || true
  if [ "$(git rev-parse --is-shallow-repository)" = false ]; then
    git log --format= --name-only --diff-filter=A HEAD | grep -E "$names" | sort -u \
      | sed 's/^/key file in the history: /' || true
    git log --format='commit %h' -p -a --no-ext-diff --no-textconv --no-renames HEAD \
      | LC_ALL=C awk '/^commit [0-9a-f]+$/ { commit = $2 } /^\+/ { print commit " " substr($0, 2) }' \
      | { LC_ALL=C grep -aE -e "$regex" || true; } | cut -d' ' -f1 | sort -u \
      | sed 's/^/private key in commit: /'
  fi
}

self_test() {
  local body
  dir="$(mktemp -d)"
  trap 'rm -rf "$dir"' EXIT
  cd "$dir"
  git init -q .
  git config user.name test
  git config user.email test@example.com
  body="$(printf 'A%.0s' {1..60})"
  expect() { # <found|clean> <what>
    git add -A -f
    git commit -qm "$2"
    local got=clean
    [ -z "$(findings)" ] || got=found
    [ "$got" = "$1" ] || { echo "Self-test failed: $2 is $got, expected $1." >&2; exit 1; }
    # A clean start for the next case, history included.
    git update-ref -d HEAD
    git rm -rqf --cached . >/dev/null 2>&1 || true
    find . -mindepth 1 -maxdepth 1 ! -name .git -exec rm -rf {} +
  }
  printf 'untrusted comment: minisign public key 1234\nRWQf6LRCGA9i%s\n' "$body" >main.pub
  expect clean 'a public key'
  printf 'untrusted comment: minisign encrypted %s key\nabc\n' secret >notes.txt
  expect found 'a minisign secret key'
  printf 'RW%s%s\n' RTY0Iy "$body" >notes.txt
  expect found 'a minisign secret key without its comment'
  printf 'U0%s%s\n' xTY0Iy "$body" >notes.txt
  expect found 'a minisign 2 secret key without its comment'
  printf -- '-----BEGIN %s KEY-----\n' 'RSA PRIVATE' >notes.txt
  expect found 'a PEM private key'
  echo x >lisek-main.key
  expect found 'a file named .key'
  mkdir keys && echo x >keys/anything
  expect found 'a file in a key folder'
  printf -- '-----BEGIN %s KEY-----\n' 'OPENSSH PRIVATE' >gone.txt
  git add -A && git commit -qm 'key added' && git rm -q gone.txt && echo x >other.txt
  expect found 'a key removed by a later commit'
  echo "Self-test passed."
}

if [ "${1:-}" = --self-test ]; then
  self_test
  exit 0
fi

cd "$(git rev-parse --show-toplevel)"
found="$(findings)"
if [ -n "$found" ]; then
  echo "$found" >&2
  echo "A private key must never be in the repository. Treat it as leaked: make a new one." >&2
  exit 1
fi
echo "No private keys found."

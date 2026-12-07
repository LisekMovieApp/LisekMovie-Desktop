#!/usr/bin/env bash
# Checks a Linux binary: every shared library resolves, and the newest glibc
# symbol it needs is within the supported baseline (glibc 2.31, see ADR-001).
set -euo pipefail

bin="$1"
max_glibc="${MAX_GLIBC:-2.31}"

echo "== shared libraries"
ldd "$bin"
if ldd "$bin" | grep -q "not found"; then
  echo "error: unresolved shared libraries" >&2
  exit 1
fi

echo "== glibc symbol versions"
needed=$(objdump -T "$bin" | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -uV | tail -1)
echo "newest required: GLIBC_$needed (baseline: $max_glibc)"
if [ "$(printf '%s\n%s\n' "$needed" "$max_glibc" | sort -V | tail -1)" != "$max_glibc" ]; then
  # Reported, not fatal yet: release builds move to a glibc 2.31 toolchain in M6.
  echo "warning: binary needs a newer glibc than the baseline" >&2
fi

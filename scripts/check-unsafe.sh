#!/usr/bin/env bash
# The workspace lint is `unsafe_code = "deny"` only so src-tauri can allow its one audited call; every
# other crate root must forbid unsafe, and src-tauri's allow must stay the single one in audio.rs.
set -euo pipefail
cd "$(dirname "$0")/.."

fail=0
members=$(sed -n 's/^members = \[\(.*\)\]$/\1/p' Cargo.toml | tr -d '"' | tr ',' ' ')
[ -n "$members" ] || { echo "unsafe: no workspace members found in Cargo.toml" >&2; exit 1; }
for m in $members; do
  [ "$m" = src-tauri ] && continue
  for root in "$m"/src/lib.rs "$m"/src/main.rs "$m"/src/bin/*.rs; do
    [ -f "$root" ] || continue
    grep -q '^#!\[forbid(unsafe_code)\]' "$root" || { echo "unsafe: $root lacks #![forbid(unsafe_code)]" >&2; fail=1; }
  done
done
allows=$(git grep -l 'allow(unsafe_code)' -- '*.rs' || true)
if [ "$allows" != src-tauri/src/audio.rs ] || [ "$(git grep -c 'allow(unsafe_code)' -- src-tauri/src/audio.rs | cut -d: -f2)" != 1 ]; then
  echo "unsafe: allow(unsafe_code) must appear once, in src-tauri/src/audio.rs (found: ${allows:-none})" >&2
  fail=1
fi
exit "$fail"

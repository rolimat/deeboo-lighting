#!/usr/bin/env bash
# The Rust toolchain pin and the dev image's Rust version must be the same, or rustup reinstalls the
# pinned toolchain on every container run (and offline commits fail).
set -euo pipefail
cd "$(dirname "$0")/.."

pin=$(sed -n 's/^channel = "\(.*\)"$/\1/p' rust-toolchain.toml)
image=$(sed -n 's/^FROM rust:\([0-9][0-9.]*\)-.*/\1/p' docker/Dockerfile | head -1)
if [ -z "$pin" ] || [ -z "$image" ] || [ "$pin" != "$image" ]; then
  echo "toolchain: rust-toolchain.toml says '${pin}', docker/Dockerfile says '${image}'; change them together" >&2
  exit 1
fi

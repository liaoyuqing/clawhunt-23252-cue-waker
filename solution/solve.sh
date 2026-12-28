#!/usr/bin/env bash
# Applies the reference solution to a starter crate and runs its tests.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TARGET="${TARGET:-$ROOT/environment}"
git -C "$TARGET" apply --whitespace=nowarn "$ROOT/solution/reference.patch"
cargo test --release --manifest-path "$TARGET/Cargo.toml"

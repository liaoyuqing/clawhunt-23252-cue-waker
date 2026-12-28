#!/usr/bin/env bash
# Rebuilds the starter in a fresh temporary directory and records every exit code.
set +e
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
WORK=/tmp/cue-clean
rm -rf "$WORK"
mkdir -p "$WORK"
cp -r "$ROOT/environment" "$WORK/crate"
rm -rf "$WORK/crate/target"
{
  echo "### date (UTC)"
  date -u
  echo "### uname"
  uname -a
  echo "### toolchain"
  rustc --version
  cargo --version
  git --version
  echo "### cpus / memory"
  nproc
  head -3 /proc/meminfo
  cd "$WORK/crate" || exit 1
  echo "### cargo build --release --locked"
  cargo build --release --locked
  echo "EXIT=$?"
  echo "### cargo test --release --locked"
  cargo test --release --locked
  echo "EXIT=$?"
  echo "### cargo fmt --check"
  cargo fmt --check
  echo "EXIT=$?"
  echo "### cargo clippy --all-targets -- -D warnings"
  cargo clippy --all-targets -- -D warnings
  echo "EXIT=$?"
  echo "### harness build"
  cd "$ROOT" || exit 1
  cargo build --release --manifest-path harness/Cargo.toml
  echo "EXIT=$?"
} > "$ROOT/verification/clean-environment.log" 2>&1
cat "$ROOT/verification/clean-environment.log"

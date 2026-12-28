#!/usr/bin/env bash
# One-shot verification: clean starter rebuild, then both graded arms.
set +e
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
bash "$ROOT/verification/run-clean.sh" > /dev/null 2>&1
bash "$ROOT/verification/run-eval.sh"

#!/usr/bin/env bash
# Full regeneration of every evidence file from the final source tree.
set +e
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
bash "$ROOT/verification/run-clean.sh" > /dev/null 2>&1
bash "$ROOT/verification/run-eval.sh" full
bash "$ROOT/verification/run-trial.sh"

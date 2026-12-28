#!/usr/bin/env bash
# Runs the graded arms inside the 4-CPU / 4-GiB / offline task container.
# Usage: run-eval.sh [full|reference-only]
set +e
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT" || exit 1
mkdir -p evidence
export CARGO_TERM_COLOR=never
MODE="${1:-full}"
if [ "$MODE" = "full" ]; then
  {
    echo "### command: make eval ARM=starter"
    make eval ARM=starter
    echo "EXIT=$?"
  } > evidence/eval-starter.console.log 2>&1
fi
{
  echo "### command: make eval ARM=reference"
  make eval ARM=reference
  echo "EXIT=$?"
} > evidence/eval-reference.console.log 2>&1
cat evidence/eval-starter.console.log evidence/eval-reference.console.log > evidence/eval-console.log 2>/dev/null
grep -E "EXIT=|\"score\"|\"exit_code\"" evidence/eval-reference.console.log | head -5

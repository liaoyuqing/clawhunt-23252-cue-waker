#!/usr/bin/env bash
# Grades the blind model-trial patch in the same 4-CPU / 4-GiB / offline image.
set +e
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT" || exit 1
export CARGO_TERM_COLOR=never
OUT=evidence/model-trial/trial-run
mkdir -p "$OUT"
{
  echo "### command: make eval ARM=candidate CAND=$OUT/candidate.patch OUT=$OUT"
  make eval ARM=candidate CAND="$OUT/candidate.patch" OUT="$OUT"
  echo "EXIT=$?"
} > "$OUT/eval-console.log" 2>&1
grep -E "EXIT=|\"score\"|\"exit_code\"" "$OUT/eval-console.log" | head -5

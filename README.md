# cue-waker: Cue async wait registry performance task

A complete Harbor-style task package for one expert-level Performance
Optimization problem in the **concurrent runtime** domain. The solver gets a
correct but fully serialized Rust wait registry (`cue-waker`) and must turn
it into a sharded, lock-free-wake implementation without changing its public
API or safety semantics. Everything needed to reproduce the environment, the
reference solution, the grading and the evidence lives in this repository.

## Repository layout

```text
instruction.md                 task statement shown to the solver
task.toml                      Harbor-style task metadata (4 CPUs, 4 GiB, offline)
environment/                   starter crate + Dockerfile (Rust 1.85, rustfmt, clippy)
  Cargo.toml, Cargo.lock       std-only crate, package cue-waker
  src/lib.rs                   frozen public re-exports
  src/registry/mod.rs          starter: one global Mutex, linear-scan slot table
  tests/smoke.rs               two starter smoke tests
solution/reference.patch       reference solution against the starter (git apply)
solution/solve.sh              applies the patch and runs the tests
bench/cue_bench.rs             two synthetic loads, public API only
tests/hidden/                  five hidden contract groups (zz_g1..zz_g5)
tests/mutants/                 three wrong-solution patches over the reference
harness/                       offline grader: builds, tests, replays, benchmarks
rubric/rubric.yaml             100-point rubric mapped to executable checks
rubric/blocking.yaml           blocking criteria and their markers
evidence/                      program-produced grading evidence (see below)
verification/                  verification scripts and clean-environment log
licenses/                      MIT, CC BY 4.0, third-party inventory
```

## Quick start

Host with Rust 1.85 (or the task image):

```bash
cd environment
cargo build --release --locked
cargo test --release --locked       # starter smoke tests: 2 passed
cargo fmt --check                   # exit 0
cargo clippy --all-targets -- -D warnings   # exit 0
```

Build the exact task image and run the graded arms inside it (4 CPUs,
4 GiB, no network):

```bash
make image                          # docker build environment -> cue-waker:1.85
docker run --rm --network=none --cpus=4 --memory=4g \
  -v "$(pwd)":/work -w /work cue-waker:1.85 bash verification/run-all.sh
```

Or run the grader on the host:

```bash
make eval ARM=starter               # functional 25, performance 0, style 10, scope 10 => 45, exit 1
make eval ARM=reference             # 100 points, exit 0
make eval ARM=candidate CAND=path/to/candidate.patch OUT=evidence/attempt
```

The grader writes `<OUT>/starter.json` (or `reference.json` / `candidate.json`),
`<OUT>/bench/rounds.csv`, `<OUT>/mutants.json`, `<OUT>/build.log`,
`<OUT>/hidden.log`, `<OUT>/quality.log`.

## The task

### Public API (frozen)

- `Registry::new() -> Registry` (also `Default`), `Send + Sync`
- `register(&self, key: u64, waker: Waker) -> Ticket`
- `wake_one(&self, key: u64) -> bool`
- `cancel(&self, ticket: Ticket) -> bool`
- `Ticket` is opaque and `Copy`; only `register` creates one.

### Semantics the solver must preserve

1. Every live ticket is woken or revoked at most once. `wake_one` claims at
   most one live waiter for a key, calls its waker exactly once outside every
   internal lock, and returns `true`; otherwise it returns `false`.
2. `cancel` returns `true` only for a live ticket and revokes it; a revoked
   ticket never wakes. Racing `cancel(t)` with `wake_one(key)` has exactly one
   winner.
3. A stale ticket is inert after its waiter was woken or cancelled, even when
   the internal slot is reused and even on another key.
4. A waker may re-enter `register`, `wake_one` and `cancel` on the same
   registry without deadlock or panic.
5. Keys are isolated; under concurrent stress no registration is lost, no
   waiter is woken twice, and every `true` from `wake_one` matches one waker
   call.

### Starter (correct, slow)

`environment/src/registry/mod.rs`: one `Mutex<Inner>` guards a growable
`Vec<Slot>` scanned linearly for a free slot, a `HashMap<u64, VecDeque<...>>`
of per-key waiting queues, and all three operations. `wake_one` takes the
waker under the lock and calls it after unlocking, so re-entrancy is correct
but the lock is held across the whole claim.

### Reference solution (sharded, lock-free claim)

`solution/reference.patch` rewrites the module as:

- **Key hashing into 256 shards.** Each shard owns a registration mutex, a
  fixed-size bucket table of key states, and lock-free structures used by
  `wake_one`/`cancel`.
- **Slot pages and a tagged free pool.** Slots live in 256-slot pages; a
  lock-free chain of `(slot index, generation)` pairs recycles them.
  `generation` is bumped on every release and carried in the pool link, so a
  stale claim can never win.
- **Per-key wait queue as an append-only entry table** with an atomic claim
  cursor. Registration appends `(slot, generation)` and the table doubles by
  copy-on-publish (old tables are retired until registry drop); `wake_one`
  advances the cursor with one CAS, so each entry is claimed once.
- **Per-slot tagged state.** One `AtomicU64` packs `(generation << 2) | state`
  with states `FREE/WAITING/WOKEN/CANCELLED`; the linearization point is the
  CAS `WAITING -> WOKEN` (or `WAITING -> CANCELLED`) for the exact generation.
- **Wakers never run under a lock.** The winner takes the `Waker`, releases
  the slot, then calls `wake()`. `cancel` and `wake_one` never take the shard
  mutex; only slot allocation and entry publication do.
- **Drop** frees retired tables, key states and slot pages.

Known design limits: 262,144 slots per shard (16,777,216 live waiters in
total); entry tables for a key grow with the total number of registrations
ever made on that key and are reclaimed at registry drop. The benchmark stays
well under both limits and under the 128 MiB RSS ceiling.

## Grading

`rubric/rubric.yaml` is the machine-readable rubric (`rubric/blocking.yaml`
lists blocking criteria). The grader in `harness/` executes it:

| Area | Points | Mechanism |
| --- | --- | --- |
| Code quality | 25 | Hidden contract groups `zz_g1`..`zz_g5`, 5 points each |
| Performance | 40 | Load 1 (20) and Load 2 (20), alternated starter vs arm, 2 warm-up + 7 measured rounds, median, RSS <= 128 MiB |
| Test quality | 15 | Candidate `tests/` must pass on the starter; each of 3 wrong solutions detected scores 5 |
| Modification scope | 10 | Only `src/registry/**` and `tests/**` may differ from `environment/` |
| Code style | 10 | `cargo fmt --check` (5), `cargo clippy --all-targets -- -D warnings` (5) |

Pass rule: total >= 90 **and** `blocking` empty. Hidden tests print
`BLOCKING:<code>` before failing when they observe a contract violation;
the grader also flags panics inside `src/registry`. Blocking codes: `double_wake`,
`wake_true_without_call`, `cancel_wake_both_true`, `stale_hit`,
`reentry_hang`, `reentry_panic`, `internal_panic`, `count_corruption`,
`key_leak`, `bench_invariant`, `grader_tamper`.

### Hidden contract groups (`tests/hidden/`)

| Group | Test binary | What it proves |
| --- | --- | --- |
| g1 | `zz_g1.rs` | one-to-one register/wake, empty-key false, interleaved keys, cancelled waiter skipped without losing the live one |
| g2 | `zz_g2.rs` | 8-thread cancel/wake race has exactly one winner for 300 rounds; 8-thread wake storm over 8,192 same-key waiters wakes each once |
| g3 | `zz_g3.rs` | stale tickets (cancel-freed and wake-freed) are inert across 512 slot-reuse rounds and on other keys |
| g4 | `zz_g4.rs` | a re-entrant waker calling register/cancel/wake_one on the same key and on another key finishes within 15 s, registry still usable |
| g5 | `zz_g5.rs` | key isolation; 8 x 125,000 distinct-key rounds with exact 1,000,000 wake accounting; 8 threads on 4 shared keys with exact 500,000 accounting after draining |

### Benchmark

`bench/cue_bench.rs` is compiled into the crate as `src/bin/cue_bench.rs` by the
grader; it only calls the public API. Each arm runs in a fresh process:

- `cue_bench load1`: 8 threads x 250,000 rounds of `register` then `wake_one`
  on distinct keys (2,000,000 rounds); wakers increment atomic counters; the
  process asserts that every `wake_one` returned `true` and every counter
  matches. Threshold: `starter_median_ns / arm_median_ns >= 3.00`.
- `cue_bench load2`: 65,536 waiters pre-registered on one key with individual
  `AtomicBool` flags; 16 threads loop `wake_one` until all are claimed; total
  time covers pre-registration plus wake; every flag must be true. Threshold:
  `arm_median_ns / starter_median_ns <= 0.60`.
- Peak RSS is read from `/proc/self/status` (`VmHWM`) at the end of each run;
  the arm peak must not exceed 131,072 KiB. Runner: `harness/src/main.rs`.

### Wrong solutions

| Id | Patch over the reference | Bug |
| --- | --- | --- |
| `m1_stale_generation` | `tests/mutants/m1_stale_generation.patch` | `cancel` ignores the slot generation and matches the index only |
| `m2_waker_under_lock` | `tests/mutants/m2_waker_under_lock.patch` | `wake_one` calls the waker while holding the shard mutex |
| `m3_lost_state_cas` | `tests/mutants/m3_lost_state_cas.patch` | `wake_one` claims with plain loads/stores instead of the WAITING -> WOKEN CAS |

`evidence/mutants.json` records which hidden groups fail on each wrong
solution and whether the evaluated `tests/` detect it.

## Evidence produced by real runs

All files under `evidence/` are written by programs, not by hand:

| File | Produced by | Content |
| --- | --- | --- |
| `starter.json` | `make eval ARM=starter` | score, per-group results, medians, RSS, exit code |
| `reference.json` | `make eval ARM=reference` | same for the reference patch |
| `bench/rounds.csv` | grader | every measured round: load, round, order, starter ns, arm ns, peak RSS |
| `mutants.json` | grader | per mutant: hidden failed groups, candidate-test detection, timeout |
| `build.log` | grader | rustfmt, clippy, release build and bench build output |
| `hidden.log` | grader | raw output of the five hidden groups |
| `quality.log` | grader | raw output of candidate tests on starter and on each mutant |
| `eval-starter.console.log`, `eval-reference.console.log`, `eval-console.log` | `verification/run-eval.sh` | full `make eval` console output with exit codes |
| `model-trial/` | blind trial runner + grader | prompt, raw answer, candidate patch, per-item score and rerun evidence |

Headline values from the recorded 4-CPU, 4-GiB, offline run:

| Check | Starter | Reference |
| --- | --- | --- |
| Hidden contract groups g1..g5 | 25/25, all pass | 25/25, all pass |
| Load 1 median (starter time / arm time) | 605.80 ms (ratio 1.00) | 95.54 ms, **6.34x** (gate 3.00x) |
| Load 2 median (arm time / starter time) | 3746.83 ms (ratio 1.00) | 44.01 ms, **0.0117x** (gate 0.60x) |
| Peak RSS load1 / load2 | 2308 / 8692 KiB | 37584 / 10312 KiB (limit 131072 KiB) |
| Test quality | 0/15 | 15/15 (8 tests pass on starter; 3/3 wrong solutions detected) |
| Scope / code style | 10/10, 10/10 (fmt and clippy clean) | 10/10, 10/10 (fmt and clippy clean) |
| Performance points | 0/40 | 40/40 |
| Total / harness exit / `make` exit | 45 / 1 / 2 | 100 / 0 / 0 |

Raw inputs: `evidence/starter.json`, `evidence/reference.json`,
`evidence/bench/rounds.csv` (7 measured rounds per load and arm, 2 warm-up
rounds discarded), `evidence/mutants.json`, `evidence/build.log`,
`evidence/hidden.log`, `evidence/quality.log`,
`evidence/eval-starter.console.log`, `evidence/eval-reference.console.log`.
Environment: `cue-waker:1.85` image (rustc 1.85.1, rustfmt 1.8.0, clippy 0.1.85),
4 CPUs, 4 GiB, network disabled. The host was shared during measurement, so
the grader alternated starter and arm binaries within every round.

## Model trial

See `evidence/model-trial/README.md` for the protocol, model version, input
summary, raw answer, patch, per-item score and rerun output. Headline: a blind
run by DeepSeek V4.1 Flash, limited to `instruction.md` and the starter crate,
scored **100/100 (exit 0)** in the 4-CPU / 4-GiB / offline image: hidden groups
25/25, load 1 24.69x, load 2 0.0118x, peak RSS 2668/9780 KiB, 11 tests pass on
the starter and detect all three wrong solutions, scope and style clean.

## Verification

`verification/README.md` describes the scripts; `verification/clean-environment.log`
is the raw clean-environment build/test/style log; `verification/requirements-round.md`
and `verification/proposal-round.md` map every acceptance criterion and every
proposal promise to the artifact and evidence that satisfies it.

## Licensing and provenance

- Code, tests, mutants, benchmark and grader: MIT (`LICENSE`, `licenses/MIT.txt`).
- `instruction.md`, `rubric/`, `README.md`, prose: CC BY 4.0
  (`licenses/CC-BY-4.0.md`), which explicitly permits AI training, evaluation,
  modification and redistribution with attribution.
- External inputs: only the Rust 1.85 toolchain and the `rust:1.85-bookworm`
  image; inventory in `licenses/THIRD_PARTY.md`. Zero external crates.
- All names, source, tests, mutants, docs and benchmark data are original; the
  loads use synthetic keys, atomic counters and flags only. No production
  data, credentials, personal data, trademarks or third-party content is used.
- The model-trial output is evidence only; it is not merged into the task
  source and not relicensed.

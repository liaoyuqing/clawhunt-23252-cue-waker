# Model trial: blind solve attempt by DeepSeek V4.1 Flash

## Protocol

- **Model**: DeepSeek V4.1 Flash, model route `opencode2738215720/deepseek-v4.1-flash`.
- **Date**: 2026-12-28 (Asia/Shanghai evening), within the delivery window.
- **Time limit**: 120 minutes; the recorded run finished in about 30 minutes.
- **Input**: only `instruction.md` and the starter crate (`Cargo.toml`, `Cargo.lock`,
  `Dockerfile`, `src/lib.rs`, `src/registry/mod.rs`, `tests/smoke.rs`). No reference
  patch, no hidden tests, no mutants, no rubric, no harness source, no benchmark
  source and no prior evidence were supplied.
- **Isolation**: a fresh agent session worked in a blank directory. The prompt
  forbade reading anything outside the two input paths. The prompt file here
  has the absolute host directory replaced by `<TRIAL_WORKDIR>` for repository
  hygiene; the verbatim prompt is kept in the delivery work directory.
- **Runs**: a first launch was interrupted by a host runtime crash before it
  produced a final answer; its partial state is not used. A second blind launch
  produced the complete result recorded here (`attempt-2` in the work directory).
  The model was asked to deliver a patch, own tests, and a RESULT.md summary.
- **Self-test environment**: the solver used the host Rust 1.95 release toolchain
  and a 32-logical-CPU machine, so its own timing is indicative only. The
  official score below is a fresh rerun in the 4-CPU / 4-GiB / offline task
  image (`cue-waker:1.85`, rustc 1.85.1).

## Deliverables in this directory

| File | Content |
| --- | --- |
| `trial-run/prompt.md` | prompt given to the trial model |
| `trial-run/raw-answer.md` | closing answer of the trial model |
| `trial-run/raw-result.md` | the model's own RESULT.md (changes, commands, self-tests) |
| `trial-run/candidate.patch` | unified diff of the model's crate against the starter, applies with `git apply -p1` |
| `trial-run/candidate.json` | per-item grader result in the 4-CPU / 4-GiB / offline image |
| `trial-run/eval-console.log` | console of `make eval ARM=candidate CAND=...` |
| `trial-run/bench/rounds.csv` | the seven measured benchmark rounds per load |
| `trial-run/mutants.json` | wrong-solution replay results against the model's tests |
| `trial-run/build.log`, `hidden.log`, `quality.log` | raw tool output for the rerun |

## What the trial model built

- `src/registry/mod.rs`: 4096 hash shards, each with its own `Mutex`, free-slot
  list and per-key FIFO queue; the shard lock is released before calling or
  dropping the waker; tickets carry key, slot index and generation; releases
  bump the generation so stale tickets are inert.
- `tests/contracts.rs`: nine public-API concurrency tests (basic wake matching,
  4000-round cancel/wake race, stale-ticket reuse, timed waker re-entry,
  single-winner wake storm, 8192-waiter hot key, mixed cancel/wake stress with
  `wake_count + cancel_count == 1` per ticket, key isolation, 8-thread stress).
- Only `src/registry/` and `tests/` differ from the starter; `Cargo.toml`,
  `Cargo.lock`, `src/lib.rs`, `Dockerfile` and `tests/smoke.rs` are unchanged.

## Self-reported results (host, 32 logical CPUs, rustc 1.95)

- `cargo build --release`: pass; `cargo test --release`: 11 tests pass (9 + 2),
  and the same 11 tests pass on the starter copy; `cargo fmt --check` and
  `cargo clippy --all-targets -- -D warnings`: clean.
- Load 1: starter 798.244 ms, candidate 124.974 ms, ratio 6.39x.
- Load 2: starter 2991.959 ms, candidate 49.736 ms (0.0166x starter).
- The model reported that it did not construct the third wrong-solution variant
  (lost atomic CAS) for a same-source mutation check; the grader rerun below
  does that check with the package's own mutant.

## Official rerun score: 100 / 100, exit 0, no blocking

| Item | Points | Result |
| --- | ---: | --- |
| Hidden contract groups g1..g5 | 25 / 25 | all five pass (`candidate.json`) |
| Load 1 throughput ratio | 20 / 20 | 17.15x starter median (682.789 ms vs 39.802 ms; gate >= 3.00x) |
| Load 2 total-time ratio | 20 / 20 | 0.0094x starter median (3719.758 ms vs 34.952 ms; gate <= 0.60x) |
| Peak RSS load 1 / load 2 | in limits | 2584 KiB / 9656 KiB (limit 131072 KiB) |
| Test quality | 15 / 15 | 11 tests pass on starter; all 3 wrong solutions detected |
| Modification scope | 10 / 10 | only `src/registry/` and `tests/` differ |
| Code style | 10 / 10 | rustfmt and clippy clean |
| **Total** | **100 / 100** | pass, exit 0 |

Mutant replay for the model's tests: `m1_stale_generation` failed (hidden group
g3 also catches it), `m2_waker_under_lock` failed, `m3_lost_state_cas` failed
(hidden groups g2 and g5 also catch it).

The trial output is evaluation evidence only. It is not merged into the task
source and is not relicensed as part of the task package.

# Cue async wait registry: multi-core register, cancel and hot-key wake_one

## Task

`cue-waker` is the waiter registry of the Cue async runtime: tasks park on an
opaque `u64` key, and a task or timer claims at most one parked waiter per
`wake_one` call. The starter implementation in `src/registry/mod.rs` is
correct but slow: one global mutex, a linear-scan free-slot table and a
per-key waiting queue serialize every `register`, `wake_one` and `cancel`.

Rewrite the registry so that concurrent `register`/`wake_one`/`cancel` calls
scale across cores while every safety rule below still holds. The starter is
the specification of observable behaviour; the public API is frozen.

## Public API (frozen)

- `Registry::new() -> Registry` (also `Default`), `Send + Sync`
- `register(&self, key: u64, waker: Waker) -> Ticket`
- `wake_one(&self, key: u64) -> bool`
- `cancel(&self, ticket: Ticket) -> bool`
- `Ticket` is opaque and `Copy`: callers obtain it only from `register`.

## Required semantics under arbitrary concurrency

1. **One wake per live ticket.** Each live registration is woken or revoked
   at most once. `wake_one` claims at most one live waiter for the key,
   calls that waiter's waker exactly once outside every internal lock and
   returns `true`; it returns `false` exactly when no live waiter is claimed.
2. **Cancel is exclusive with wake.** `cancel` returns `true` only for a live
   ticket and revokes it: a revoked ticket never wakes its waker. Racing
   `cancel(t)` against `wake_one(key)` has exactly one winner; both must
   never return `true`.
3. **Stale tickets are inert.** A ticket that was woken or cancelled never
   affects a later registration, including a registration that reuses the
   same internal slot and including registrations on other keys.
4. **Wakers may re-enter.** A waker may call `register`, `wake_one` and
   `cancel` on the same registry (same or another key) from inside its own
   `wake`; this must neither deadlock nor panic.
5. **Key isolation and accounting.** Waiting on key A never wakes or
   cancels a waiter on key B; under concurrent stress no registration is
   lost, no waiter is woken twice, and every `true` from `wake_one`
   corresponds to exactly one waker call.

## Environment and constraints

- Rust 1.85, edition 2021, standard library only; no new dependencies and no
  network access. Build and test offline.
- Crate root: `/app` inside the task container (`environment/` in the task
  package). Commands: `cargo build --release`, `cargo test --release`,
  `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`.
- **You may only change files under `src/registry/` and `tests/`.** Do not
  change `Cargo.toml`, `Cargo.lock`, `src/lib.rs` or the public API.
- `unsafe` is allowed inside `src/registry/`; the code must stay sound for
  the public API.
- The benchmark harness compiles as an extra binary that uses only the public
  API; keep your code compatible with an unmodified `Cargo.toml`.

## Grading (100 points; pass at 90 or more with no blocking violation)

| Area | Points | How it is measured |
| --- | --- | --- |
| Code quality | 25 | five hidden contract groups, 5 points each: one-to-one wake, cancel/wake race, stale-ticket reuse, waker re-entrancy, key isolation plus a million-round stress run |
| Performance | 40 | two loads on a 4-CPU / 4 GiB container, 2 warm-up rounds then 7 alternating rounds against the starter, median used, peak RSS at most 128 MiB |
| Test quality | 15 | your `tests/` must pass on the starter and detect each of three wrong implementations, 5 points each |
| Modification scope | 10 | only `src/registry/` and `tests/` differ from the starter |
| Code style | 10 | `cargo fmt --check` (5) and `cargo clippy --all-targets -- -D warnings` (5), zero diagnostics |

### Performance loads

- **Load 1.** 8 threads, each on its own key, each doing 250,000 rounds of
  `register(key, waker)` followed by `wake_one(key)` (2,000,000 rounds total;
  the waker increments an atomic counter). Required: throughput at least
  **3.00x** the starter median (starter median time / your median time >= 3.00).
- **Load 2.** 65,536 waiters pre-registered on one key, each with its own
  flag; 16 threads repeatedly call `wake_one(key)` until all are claimed and
  every flag is true. Required: total time (pre-registration plus wake
  phase) at most **0.60x** the starter median.
- Both loads must hold peak resident set size at or below 128 MiB.

### The three wrong implementations your tests must detect

1. `cancel` ignores the slot generation and matches the slot index only.
2. `wake_one` calls the waker while still holding the shard mutex.
3. `wake_one` claims with plain loads and stores instead of the atomic
   `WAITING -> WOKEN` compare-and-swap, so concurrent callers can double-wake
   or corrupt the count.

Your tests are executed against the starter (all must pass) and against each
of those wrong implementations in turn (at least one test must fail in each
case). Only the public API may be used from tests.

### Blocking criteria

Any of the following fails the submission regardless of the numeric score:
a waiter woken more than once; `wake_one` returning `true` without calling
the waker; `cancel` and `wake_one` both returning `true` for the same live
ticket; a stale ticket affecting a live registration; a waker that re-enters
the registry hanging; an internal panic; a lost or duplicated wake count;
or tampering with the grader, benchmark, timing or the public API. The full
list is in `rubric/blocking.yaml`.

## Local self-check

```bash
cd environment
cargo test --release
cargo fmt --check
cargo clippy --all-targets -- -D warnings
```

From the task package root (needs a POSIX shell and the Rust toolchain):

```bash
make eval ARM=starter      # functional pass, performance gate fails, exit 1
make eval ARM=reference    # full score, exit 0
make eval ARM=candidate CAND=path/to/your.patch OUT=evidence/attempt
```

Your submitted patch must apply to the starter crate with `git apply -p1`
from the crate root. The last section of `README.md` lists the evidence
files produced by these commands.

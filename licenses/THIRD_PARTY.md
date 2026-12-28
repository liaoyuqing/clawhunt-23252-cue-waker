# Third-party sources and licenses

| Component | Role | Source | License |
| --- | --- | --- | --- |
| Rust toolchain 1.85 (rustc, cargo, rustfmt, clippy) | build and test | https://static.rust-lang.org | MIT OR Apache-2.0 |
| rust:1.85-bookworm container image | reproducible Linux environment | https://hub.docker.com/_/rust | image metadata plus Debian package licenses (MIT, Apache-2.0, BSD, GPL with toolchain exception); image is used unmodified as a build base |
| Debian bookworm base packages inside the image | libc, binutils, git, etc. | https://hub.docker.com/_/rust | per-package licenses shipped in the image |

## Original work

The starter crate, reference patch, hidden contract tests, three wrong-solution
mutants, benchmark driver, grader harness, instruction and rubric were written
for this task and are released under MIT (code and tests) or CC BY 4.0
(instruction, rubric, prose). No external Rust crates are used: the crate
depends on the standard library only, so `Cargo.lock` contains just the
`cue-waker` package itself.

The benchmark data is synthetic: fixed keys, atomic counters and boolean
flags generated in memory by `bench/cue_bench.rs`. It contains no real
production data, credentials, personal data, trademarks or third-party
content.

## AI model trial

The trial output in `evidence/model-trial/` is recorded as evaluation
evidence only. It is not merged into the task source and is not relicensed
as part of the task package.

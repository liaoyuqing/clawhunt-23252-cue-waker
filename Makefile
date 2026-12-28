SHELL := /bin/bash

ARM ?= reference
CAND ?=
OUT ?= evidence
ROUNDS ?= 7
WARMUP ?= 2
IMAGE ?= cue-waker:1.85

.PHONY: eval eval-starter eval-reference image eval-container clean-container test fmt clippy clean

# make eval ARM=starter | reference | candidate [CAND=path/to/patch] [OUT=evidence]
# Runs on the host toolchain; the recorded evidence was produced in the image below.
eval:
	cargo build --release --manifest-path harness/Cargo.toml
	./harness/target/release/cue_grader --arm $(ARM) $(if $(CAND),--candidate $(CAND),) --out-dir $(OUT) --rounds $(ROUNDS) --warmup $(WARMUP)

# 4 CPUs, 4 GiB, no network: the environment promised by the task.
image:
	docker build -t $(IMAGE) environment

eval-container: image
	docker run --rm --network=none --cpus=4 --memory=4g -v "$$(pwd)":/work -w /work $(IMAGE) bash verification/run-eval.sh

clean-container: image
	docker run --rm --network=none --cpus=4 --memory=4g -v "$$(pwd)":/work -w /work $(IMAGE) bash verification/run-clean.sh

eval-starter:
	$(MAKE) eval ARM=starter

eval-reference:
	$(MAKE) eval ARM=reference

test:
	cd environment && cargo test --release

fmt:
	cd environment && cargo fmt --check

clippy:
	cd environment && cargo clippy --all-targets -- -D warnings

clean:
	rm -rf target harness/target environment/target environment/src/bin/cue_bench.rs

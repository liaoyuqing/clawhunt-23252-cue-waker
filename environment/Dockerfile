FROM rust:1.85-bookworm

# The task uses rustfmt and clippy as part of the code-style score.
RUN rustup component add rustfmt clippy

ENV CARGO_NET_OFFLINE=true
ENV RUST_BACKTRACE=1
ENV CARGO_TERM_COLOR=never

WORKDIR /app

COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY tests ./tests

RUN cargo build --release --locked && cargo test --release --locked --no-run

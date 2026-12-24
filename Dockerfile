# syntax=docker/dockerfile:1

FROM rust:1-bookworm AS builder
WORKDIR /build

COPY Cargo.toml Cargo.lock build.rs ./
COPY src ./src

RUN cargo build --release --locked

FROM debian:bookworm-slim

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder /build/target/release/side /usr/local/bin/side
COPY --from=builder /build/target/release/pack /usr/local/bin/pack

# Project files (scripts/, bin/) are mounted here
WORKDIR /workspace
ENV SIDE_HOME=/root/.config/side

ENTRYPOINT ["side"]

# syntax=docker/dockerfile:1.7
#
# IP-protected Chipzen Rust bot image.
#
# Multi-stage build that compiles the bot to a single, statically-
# linked release binary in the builder stage, then ships only that
# binary + the model weights in the runtime stage. The runtime image
# contains no readable Rust source for your strategy code — only the
# stripped binary.
#
# Build:   docker build --platform linux/amd64 -t my-bot:test .
# Export:  docker save my-bot:test | gzip > my-bot.tar.gz

# -----------------------------------------------------------------------------
# Stage 1: cargo build --release. The .rs source lives only in this stage and
# is discarded before the runtime stage starts.
# -----------------------------------------------------------------------------
FROM rust:1-slim-bookworm AS builder

WORKDIR /build

RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        pkg-config \
        libssl-dev \
    && rm -rf /var/lib/apt/lists/*

# Bring in the bot source + manifest.
COPY Cargo.toml ./
COPY src/ ./src/


# Emit hardware POPCNT / BMI2 / AVX2 instructions for bitwise inference
ENV RUSTFLAGS="-C target-cpu=x86-64-v3"

RUN cargo build --release --bin bot \
    && cp target/release/bot /build/bot \
    && rm -rf src/ target/ Cargo.toml

# -----------------------------------------------------------------------------
# Stage 2: Runtime. Only the compiled binary, model weights + ENTRYPOINT.
# -----------------------------------------------------------------------------
FROM debian:12-slim

RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        ca-certificates \
        libssl3 \
        dumb-init \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /bot

# Copy the compiled binary from the builder stage.
COPY --from=builder /build/bot /bot/bot
RUN chmod +x /bot/bot

# Copy the trained bitwise model file into /bot/champions/
# (matches CHAMPION_PATH = "champions/ternary_ultronic.bin" in src/lib.rs)
COPY champions/ternary_ultronic_merge3.bin /bot/champions/ternary_ultronic_merge3.bin

# Run as non-root and clear setuid/setgid bits.
RUN groupadd --system --gid 10001 bot \
    && useradd --system --uid 10001 --gid bot --home-dir /bot --shell /usr/sbin/nologin bot \
    && chown -R bot:bot /bot \
    && find / -xdev -perm /6000 -type f -exec chmod a-s {} +
USER 10001

ENTRYPOINT ["dumb-init", "/bot/bot"]

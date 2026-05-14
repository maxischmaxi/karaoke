# syntax=docker/dockerfile:1.7

# ---------- builder ----------
FROM rust:1.94-slim AS builder

RUN apt-get update && apt-get install -y --no-install-recommends \
        pkg-config \
        libssl-dev \
        cmake \
        clang \
        ca-certificates \
        protobuf-compiler \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /src

COPY Cargo.toml ./
COPY Cargo.lock* ./
COPY src ./src
COPY tests ./tests

# ort downloads ONNX Runtime at build time and links it statically.
ENV ORT_STRATEGY=download
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --bin karaoke && \
    cp target/release/karaoke /usr/local/bin/karaoke && \
    strip /usr/local/bin/karaoke


# ---------- runtime ----------
FROM debian:bookworm-slim AS runtime

RUN apt-get update && apt-get install -y --no-install-recommends \
        ffmpeg \
        ca-certificates \
        libgomp1 \
        fonts-inter \
        fonts-noto-core \
        fontconfig \
    && rm -rf /var/lib/apt/lists/* \
    && fc-cache -f

COPY --from=builder /usr/local/bin/karaoke /usr/local/bin/karaoke

# Persist the model cache across runs by mounting a volume here.
ENV KARAOKE_CACHE_DIR=/cache
VOLUME ["/cache", "/work"]
WORKDIR /work

ENTRYPOINT ["karaoke"]

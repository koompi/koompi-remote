# syntax=docker/dockerfile:1.7
#
# KOOMPI Remote rendezvous + relay server.
# Build from the WORKSPACE ROOT (the build needs the whole Cargo workspace):
#
#   docker build -f crates/kr-server/Dockerfile -t koompi/kr-server .
#   docker run -d --name kr-server -p 47800:47800 -p 47801:47801 \
#       -e KR_PUBLIC_RELAY_HOST=remote.example.org koompi/kr-server
#
# Persistent state (the ID-binding log) lives in the /data volume; mount it so
# ID ownership survives container re-creation:
#   docker run -d -v kr-data:/data -p 47800:47800 -p 47801:47801 koompi/kr-server
#
# All flags are also env vars: KR_RENDEZVOUS, KR_RELAY, KR_PUBLIC_RELAY_HOST,
# KR_PUBLIC_RELAY_PORT, KR_DATA_DIR, KR_BINDING_TTL_DAYS, KR_PAIRING_TIMEOUT,
# KR_RELAY_IDLE_TIMEOUT, KR_RELAY_MAX_BYTES, KR_RELAY_MAX_RATE, KR_RELAY_MAX_SESSION,
# KR_MAX_CONNECTIONS, KR_MAX_CONNS_PER_IP, KR_MAX_PENDING_PER_TARGET,
# KR_MAX_PENDING_PER_PAIR, KR_CONN_RATE_*, KR_CONNECT_RATE_*, KR_LOG_FORMAT;
# log filter via RUST_LOG.
# (Crate-specific ignore rules live in Dockerfile.dockerignore next to this file.)

ARG RUST_VERSION=1.99

FROM rust:${RUST_VERSION}-slim-bookworm AS build
WORKDIR /src
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p kr-server \
 && install -Dm755 target/release/kr-server /out/kr-server \
 && install -d -m 0700 -o 65532 -g 65532 /out/data

# glibc runtime matching the bookworm builder; no shell, runs as uid 65532.
FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=build /out/kr-server /usr/local/bin/kr-server
COPY --from=build --chown=65532:65532 /out/data /data
ENV RUST_LOG=info \
    KR_LOG_FORMAT=json \
    KR_DATA_DIR=/data
VOLUME ["/data"]
EXPOSE 47800/tcp 47801/tcp
USER nonroot:nonroot
ENTRYPOINT ["/usr/local/bin/kr-server"]

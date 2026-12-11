#!/usr/bin/env bash
# Build KOOMPI Remote for Windows (64-bit) in a Debian container, from macOS or Linux with
# Docker: "KOOMPI_Remote_x.y.z_x64-setup.exe". Cross-compiled with MinGW
# (x86_64-pc-windows-gnu) and packed by Tauri's NSIS bundler (NSIS 3.11, Debian 13), so no
# Windows PC or Microsoft SDK is needed. Same approach as KOOMPI Lab's
# packaging/windows/build-in-docker.sh.
#
#   packaging/windows/build-in-docker.sh [out-dir]   # default: packaging/windows/out
#   packaging/windows/build-in-docker.sh check       # Windows clippy only, no installer
#
# The setup is not code-signed yet: Windows shows "Unknown publisher" and SmartScreen's
# "Windows protected your PC" (More info > Run anyway).
# The setup installs for the current user (no administrator needed) and fetches Microsoft
# Edge WebView2 if the PC lacks it (Windows 10/11 normally have it).
# 15-25 minutes the first time; Docker volumes named koompi-remote-win-* keep the
# toolchain, packages and compiled code, so later builds take a few minutes.
# `docker volume rm $(docker volume ls -q -f name=koompi-remote-win-)` forgets them.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../.." && pwd)"
mode=build
if [ "${1:-}" = check ]; then mode=check; shift; fi
out="${1:-$here/out}"
mkdir -p "$out"

docker run --rm -e MODE="$mode" \
  -v "$repo:/src:ro" -v "$out:/out" \
  -v koompi-remote-win-apt:/var/cache/apt/archives \
  -v koompi-remote-win-rust:/opt/rust \
  -v koompi-remote-win-target:/opt/target \
  -v koompi-remote-win-cache:/root/.cache \
  -v koompi-remote-win-pnpm:/root/.local/share/pnpm \
  node:22-trixie bash -euo pipefail -c '
    rm -f /etc/apt/apt.conf.d/docker-clean
    apt-get update -qq
    apt-get install -y -qq --no-install-recommends \
      gcc-mingw-w64-x86-64 g++-mingw-w64-x86-64 binutils-mingw-w64-x86-64 nsis >/dev/null
    export RUSTUP_HOME=/opt/rust/rustup CARGO_HOME=/opt/rust/cargo PATH=/opt/rust/cargo/bin:$PATH
    if ! command -v rustup >/dev/null; then
      curl -sSf https://sh.rustup.rs | sh -s -- -y -q --profile minimal --default-toolchain none --no-modify-path
    fi
    # The Rust version the project is tested with (README).
    rustup -q toolchain install 1.99.1 --profile minimal --component clippy --target x86_64-pc-windows-gnu
    rustup -q default 1.99.1
    npm install -g -s pnpm@11.7.0

    rm -rf /build && mkdir /build
    tar -C /src --exclude=./.git --exclude=node_modules --exclude=./target \
      --exclude=./apps/desktop/dist --exclude="./packaging/*/out" --exclude=./kr-data \
      --exclude=.env --exclude=./.impeccable \
      -cf - . | tar -C /build -xf -
    cd /build
    rustc --version
    export CARGO_TARGET_DIR=/opt/target
    export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc
    target=x86_64-pc-windows-gnu
    (cd apps/desktop && pnpm install --frozen-lockfile --reporter=silent)

    if [ "$MODE" = check ]; then
      (cd apps/desktop && pnpm build >/dev/null)
      cargo clippy --locked --target $target --all-targets -p koompi-remote -p kr-session \
        -p kr-media -p kr-input -p kr-net -p kr-proto -p kr-cli -- -D warnings
      echo "Windows clippy: clean"
      exit 0
    fi

    (cd apps/desktop && pnpm tauri build --target $target --bundles nsis)
    # Release file name without spaces: "KOOMPI_Remote_x.y.z_x64-setup.exe".
    for f in /opt/target/$target/release/bundle/nsis/*-setup.exe; do
      cp "$f" "/out/$(basename "$f" | tr " " _)"
    done
    ls -la /out
  '

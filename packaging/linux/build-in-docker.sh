#!/usr/bin/env bash
# Build KOOMPI Remote for Linux PCs (x86_64) in a Debian 12 container, from macOS, Windows
# (WSL) or any Linux with Docker:
#
#   KOOMPI_Remote_x.y.z_amd64.AppImage    any distribution, Arch and KOOMPI OS included
#
#   packaging/linux/build-in-docker.sh [--packages] [out-dir]   # default: packaging/linux/out
#
# The AppImage is the Linux release: one file for every distribution, and it updates itself.
# --packages adds the ones for a package manager, which don't:
#   KOOMPI_Remote_x.y.z_amd64.deb         Debian, Ubuntu, Linux Mint
#   KOOMPI_Remote_x.y.z_x86_64.rpm        Fedora, openSUSE, RHEL and the like
#
# Debian 12 (glibc 2.36, PipeWire 0.3.65): the oldest base the screen capture builds on, as its
# PipeWire bindings (libspa 0.10) need PipeWire 0.3.65 headers; Ubuntu 22.04's 0.3.48 fails. So
# the files run on Debian 12 and newer, Ubuntu 24.04 and newer, Linux Mint 22, Fedora 37 and
# newer, and KOOMPI OS, but not on Ubuntu 22.04 or Mint 21 (glibc 2.35). On Apple silicon the x86_64 build
# runs emulated: 30-60 minutes the first time. Docker volumes named koompi-remote-linux-* keep
# the toolchain, packages and compiled code, so later builds take minutes.
# `docker volume rm $(docker volume ls -q -f name=koompi-remote-linux-)` forgets them.
#
# Updates: with TAURI_SIGNING_PRIVATE_KEY (and its password) in the environment, from
# `source packaging/signing-env.sh`, the files are also signed for the updater and each
# signature lands next to its file (".sig"). The two variables reach the container by name only
# (`-e NAME`), never as values on the command line. Without them the build makes none.
# The files are not signed for any distribution's package manager.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../.." && pwd)"
packages=
if [ "${1:-}" = --packages ]; then packages=1; shift; fi
out="${1:-$here/out}"
mkdir -p "$out"
# The updater signing key, by name only, when this shell has it.
signing=()
if [ -n "${TAURI_SIGNING_PRIVATE_KEY:-}" ]; then
  signing+=(-e TAURI_SIGNING_PRIVATE_KEY)
  if [ -n "${TAURI_SIGNING_PRIVATE_KEY_PASSWORD+set}" ]; then signing+=(-e TAURI_SIGNING_PRIVATE_KEY_PASSWORD); fi
else
  echo "note: no TAURI_SIGNING_PRIVATE_KEY, so no updater signatures (source packaging/signing-env.sh for a release)" >&2
fi

# ${signing[@]+...}: an empty array is "unbound" for macOS bash 3.2 under set -u.
docker run --rm --platform linux/amd64 -e PACKAGES="$packages" ${signing[@]+"${signing[@]}"} \
  -v "$repo:/src:ro" -v "$out:/out" \
  -v koompi-remote-linux-apt:/var/cache/apt/archives \
  -v koompi-remote-linux-tools:/opt/tools \
  -v koompi-remote-linux-rust:/opt/rust \
  -v koompi-remote-linux-cache:/root/.cache \
  -v koompi-remote-linux-pnpm:/root/.local/share/pnpm \
  -v koompi-remote-linux-target:/opt/target \
  debian:bookworm bash -euo pipefail -c '
    export DEBIAN_FRONTEND=noninteractive
    rm -f /etc/apt/apt.conf.d/docker-clean   # keep downloaded packages in the volume
    apt-get update -qq
    # Tauri (WebKitGTK, tray, icons), then what screen capture and input link against:
    # PipeWire (Wayland capture, bindings made by bindgen with clang), XCB RandR (X11 capture),
    # GBM and EGL (wlroots capture), xkbcommon (keyboard), X11 and D-Bus.
    apt-get install -y -qq --no-install-recommends ca-certificates curl xz-utils file \
      build-essential pkg-config libssl-dev libwebkit2gtk-4.1-dev libayatana-appindicator3-dev \
      librsvg2-dev patchelf xdg-utils \
      clang libclang-dev libpipewire-0.3-dev libspa-0.2-dev libxcb1-dev libxcb-randr0-dev \
      libgbm-dev libegl-dev libwayland-dev libxkbcommon-dev libx11-dev libxtst-dev libxi-dev \
      libdbus-1-dev >/dev/null

    # Node 22 (latest 22.x, checked against nodejs.org SHASUMS) and the pnpm the project uses.
    if [ ! -x /opt/tools/node/bin/node ]; then
      base=https://nodejs.org/dist/latest-v22.x
      file=$(curl -fsSL "$base/SHASUMS256.txt" | grep -o "node-v22[0-9.]*-linux-x64.tar.xz" | head -1)
      curl -fsSLO "$base/$file"
      curl -fsSL "$base/SHASUMS256.txt" | grep " $file\$" | sha256sum -c -
      mkdir -p /opt/tools/node && tar -xJf "$file" -C /opt/tools/node --strip-components=1 && rm "$file"
    fi
    export RUSTUP_HOME=/opt/rust/rustup CARGO_HOME=/opt/rust/cargo
    export PATH=/opt/tools/node/bin:/opt/rust/cargo/bin:$PATH
    [ "$(pnpm --version 2>/dev/null)" = 11.7.0 ] || npm install -g -s pnpm@11.7.0

    # The Rust version the project is tested with (README), the same as the Windows build.
    if ! command -v rustup >/dev/null; then
      curl --proto "=https" --tlsv1.2 -fsSL https://sh.rustup.rs \
        | sh -s -- -y -q --profile minimal --default-toolchain none --no-modify-path
    fi
    rustup -q toolchain install 1.99.1 --profile minimal
    rustup -q default 1.99.1

    # A copy of the working tree, without build output or settings with secrets.
    rm -rf /build && mkdir /build
    tar -C /src --exclude=./.git --exclude=node_modules --exclude=./target \
      --exclude=./apps/desktop/dist --exclude="./packaging/*/out" --exclude=./kr-data \
      --exclude=.env --exclude=./.impeccable \
      -cf - . | tar -C /build -xf -
    cd /build
    rustc --version
    export CARGO_TARGET_DIR=/opt/target CARGO_TERM_COLOR=never
    (cd apps/desktop && pnpm install --frozen-lockfile --reporter=silent)

    # No FUSE in a container: linuxdeploy (the AppImage tool) unpacks itself instead.
    export APPIMAGE_EXTRACT_AND_RUN=1
    # x86_64 emulation (Docker on Apple silicon) refuses programs marked "AI 02" at byte 8
    # (Exec format error). Tauri clears that mark in linuxdeploy but not in its AppImage plugin.
    # Tauri 2.13 keeps its tools in ~/.cache/tauri/<tool>-<arch>/ and copies them into each
    # build, so put the plugin there first and clear the mark (the AppImage runtime ignores it).
    # The same fix as OneLab Control (packaging/linux/build-console-in-docker.sh there), whose
    # older Tauri kept the plugin at ~/.cache/tauri/linuxdeploy-plugin-appimage.AppImage.
    plugin=/root/.cache/tauri/linuxdeploy-plugin-appimage-x86_64/linuxdeploy-plugin-appimage.AppImage
    mkdir -p "$(dirname "$plugin")"
    [ -s "$plugin" ] || curl -fsSL -o "$plugin" \
      https://github.com/linuxdeploy/linuxdeploy-plugin-appimage/releases/download/continuous/linuxdeploy-plugin-appimage-x86_64.AppImage
    chmod +x "$plugin"
    printf "\0\0\0" | dd of="$plugin" bs=1 seek=8 conv=notrunc status=none

    bundle=/opt/target/release/bundle
    rm -rf "$bundle"   # only the files of this build go to out/
    nokey=()
    # createUpdaterArtifacts needs the key; without it, build the packages alone.
    [ -n "${TAURI_SIGNING_PRIVATE_KEY:-}" ] || nokey=(--config "{\"bundle\":{\"createUpdaterArtifacts\":false}}")
    # Release file names without spaces, like the Mac and Windows files:
    # "KOOMPI Remote_0.1.6_amd64.deb" -> "KOOMPI_Remote_0.1.6_amd64.deb",
    # "KOOMPI Remote-0.1.6-1.x86_64.rpm" -> "KOOMPI_Remote_0.1.6_x86_64.rpm".
    copy_out() {
      for f in "$@"; do
        [ -f "$f" ] || continue
        name=$(basename "$f" | tr " " _ | sed -E "s/^KOOMPI_Remote-([0-9.]+)-[0-9]+\.x86_64\.rpm$/KOOMPI_Remote_\1_x86_64.rpm/")
        cp "$f" "/out/$name"
        if [ -n "${TAURI_SIGNING_PRIVATE_KEY:-}" ] && [ -f "$f.sig" ]; then
          cp "$f.sig" "/out/$name.sig"
        else
          rm -f "/out/$name.sig" # an older signature would not match this file
        fi
      done
    }
    # The packages first, so they are kept even if the AppImage step fails; then the AppImage
    # from the same build (tauri bundle: no second compile), showing what linuxdeploy prints.
    if [ -n "$PACKAGES" ]; then
      (cd apps/desktop && pnpm tauri build --bundles deb,rpm ${nokey[@]+"${nokey[@]}"})
      copy_out "$bundle"/deb/*.deb "$bundle"/rpm/*.rpm
    else
      (cd apps/desktop && pnpm tauri build --no-bundle)
    fi
    (cd apps/desktop && pnpm tauri bundle --bundles appimage --verbose ${nokey[@]+"${nokey[@]}"})
    copy_out "$bundle"/appimage/*.AppImage
    ls -la /out
  '

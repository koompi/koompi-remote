#!/usr/bin/env bash
# Can KOOMPI Remote show and control a Linux desktop on Wayland? Runs a real GNOME desktop
# (Mutter, headless, no graphics card) with its real permission window in Docker, answers the
# window like a person, and prints what the app got and what a window on that desktop received.
#
#   packaging/linux/portal-check/check.sh     # needs Docker; the first run downloads and compiles
#
# Good: "first: frame", control Granted, the keys a B h i and a left button in the window, "still
# shared after the session: false", a second session without a question, and for see-only: no keys.
# KDE's KWin refuses to share its screen without a graphics card, so KDE needs a real computer.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../../.." && pwd)"
docker run --rm --shm-size 1g -v "$repo:/src:ro" \
  -v koompi-remote-portal-check-apt:/var/cache/apt/archives \
  -v koompi-remote-portal-check-target:/target -e CARGO_TARGET_DIR=/target \
  -v koompi-remote-portal-check-cargo:/usr/local/cargo/registry rust:1.99.1-trixie bash -euo pipefail -c '
    export DEBIAN_FRONTEND=noninteractive
    rm -f /etc/apt/apt.conf.d/docker-clean
    apt-get update -qq
    apt-get install -y -qq --no-install-recommends clang libclang-dev libpipewire-0.3-dev libspa-0.2-dev \
      libxcb1-dev libxcb-randr0-dev libgbm-dev libegl-dev libwayland-dev libxkbcommon-dev libx11-dev \
      libxtst-dev libxi-dev libdbus-1-dev dbus-daemon mutter xdg-desktop-portal-gnome wev pipewire \
      wireplumber gstreamer1.0-pipewire gstreamer1.0-plugins-good gstreamer1.0-plugins-base \
      gstreamer1.0-tools python3-dbus python3-gi fonts-dejavu-core adwaita-icon-theme >/dev/null
    (cd /src && cargo build -q --locked -p kr-input --example portal_check)
    for way in control see-only; do
      dbus-run-session -- bash /src/packaging/linux/portal-check/desktop.sh $way 2>/dev/null
    done'

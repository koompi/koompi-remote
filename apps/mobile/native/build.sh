#!/bin/sh
# Builds the Rust core (crates/kr-mobile) and puts it where the app's native
# module expects it. Run it before `exact build`, and again after a change in
# crates/.
#
#   native/build.sh            simulator, iPhone/iPad and Android
#   native/build.sh ios-sim | ios | android
#
# iOS:     a static framework, linked into the app itself, so the app has no
#          nested code to sign.
# Android: a library with the core as a raw resource. Exact packages no
#          `lib/*.so` other than its own, so KrCore.kt unpacks and loads it
#          (README.md, "Rust on Android").
set -eu

here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../../.." && pwd)
module="$here/../modules/remote"
# Its own folder: a build here never waits for, or rebuilds, the desktop's.
export CARGO_TARGET_DIR="$repo/target/mobile"
# The build machine's paths don't belong in a public app.
export RUSTFLAGS="--remap-path-prefix=$repo=koompi-remote --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo"

core() { (cd "$repo" && cargo rustc --locked -p kr-mobile --lib --profile mobile --target "$1" --crate-type "$2"); }

apple() { # <rust target> <sdk> <platform name>
    IPHONEOS_DEPLOYMENT_TARGET=16.0 core "$1" staticlib
    out="$module/ios/Frameworks/$2/KrMobile.framework"
    rm -rf "$out"
    mkdir -p "$out/Headers" "$out/Modules"
    cp "$CARGO_TARGET_DIR/$1/mobile/libkr_mobile.a" "$out/KrMobile"
    cp "$repo/crates/kr-mobile/include/kr_mobile.h" "$out/Headers/"
    cat > "$out/Modules/module.modulemap" <<MAP
framework module KrMobile {
  header "kr_mobile.h"
  export *
}
MAP
    cat > "$out/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>KrMobile</string>
<key>CFBundleIdentifier</key><string>org.koompi.remote.core</string>
<key>CFBundleName</key><string>KrMobile</string>
<key>CFBundlePackageType</key><string>FMWK</string>
<key>CFBundleShortVersionString</key><string>1.0</string>
<key>CFBundleVersion</key><string>1</string>
<key>CFBundleSupportedPlatforms</key><array><string>$3</string></array>
<key>MinimumOSVersion</key><string>16.0</string>
</dict></plist>
PLIST
    echo "$out ($(du -h "$out/KrMobile" | cut -f1 | tr -d ' '))"
}

android() {
    sdk="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
    ndk="${ANDROID_NDK_HOME:-$sdk/ndk/27.1.12297006}"
    bin=$(echo "$ndk"/toolchains/llvm/prebuilt/*/bin)
    if [ ! -x "$bin/aarch64-linux-android29-clang" ]; then
        echo "Install the Android NDK 27.1.12297006, or set ANDROID_NDK_HOME." >&2
        exit 2
    fi
    export CC_aarch64_linux_android="$bin/aarch64-linux-android29-clang"
    export AR_aarch64_linux_android="$bin/llvm-ar"
    export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CC_aarch64_linux_android"
    # Pages are 16 KiB on newer phones.
    RUSTFLAGS="$RUSTFLAGS -C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-soname,libkr_mobile.so"
    core aarch64-linux-android cdylib
    work=$(mktemp -d)
    mkdir -p "$work/res/raw" "$module/android"
    "$bin/llvm-strip" --strip-unneeded -o "$work/res/raw/kr_core" \
        "$CARGO_TARGET_DIR/aarch64-linux-android/mobile/libkr_mobile.so"
    cat > "$work/AndroidManifest.xml" <<'XML'
<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="org.koompi.remote.core"/>
XML
    # Same input, same bytes: fixed dates and order.
    find "$work" -exec touch -t 200001010000 {} +
    rm -f "$module/android/kr-core.aar"
    (cd "$work" && zip -X -q "$module/android/kr-core.aar" AndroidManifest.xml res/raw/kr_core)
    echo "$module/android/kr-core.aar ($(du -h "$work/res/raw/kr_core" | cut -f1 | tr -d ' ') core)"
    rm -rf "$work"
}

case "${1:-all}" in
    ios-sim) apple aarch64-apple-ios-sim iphonesimulator iPhoneSimulator ;;
    ios) apple aarch64-apple-ios iphoneos iPhoneOS ;;
    android) android ;;
    all)
        apple aarch64-apple-ios-sim iphonesimulator iPhoneSimulator
        apple aarch64-apple-ios iphoneos iPhoneOS
        android
        ;;
    *) sed -n '2,8p' "$0" >&2; exit 2 ;;
esac

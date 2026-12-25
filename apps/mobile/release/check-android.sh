#!/usr/bin/env bash
# Checks that R8 left the native methods' parameters alone (KrCore.kt).
#   release/check-android.sh <app.apk | app.aab | classes.dex>
set -euo pipefail
sdk=${ANDROID_HOME:?set it to the Android SDK}
dexdump=$(ls -d "$sdk"/build-tools/*/dexdump | sort -V | tail -1)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
case $1 in
  *.dex) cp "$1" "$work/" ;;
  *) unzip -q -j "$1" '*.dex' -d "$work" ;;
esac
found=$(for dex in "$work"/*.dex; do "$dexdump" "$dex"; done | awk '
  /Class descriptor/ { ours = /exact\/local\/remote\/KrCore;/ }
  ours && /name  / { split($0, a, "\x27"); name = a[2] }
  ours && /type  / { split($0, a, "\x27"); type = a[2] }
  ours && /access .*NATIVE/ { print name type }' | sort)
want=$(sort <<'LIST'
call(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;
frame(DFF[F[J)Z
key(Ljava/lang/String;Z)V
nextState(IJ)Ljava/lang/String;
pad(DFFIJ)V
releaseAll()V
screenTile(IIJLjava/nio/ByteBuffer;)J
showAll()V
start(Ljava/lang/String;)Z
takeClipboard()Ljava/lang/String;
touch(DFFIJ)V
type(Ljava/lang/String;Ljava/lang/String;)V
LIST
)
if [ "$found" != "$want" ]; then
  echo "error: the native methods in $1 don't match crates/kr-mobile/src/jni.rs" >&2
  diff <(echo "$want") <(echo "$found") >&2 || true
  exit 1
fi
echo "native methods: ok"

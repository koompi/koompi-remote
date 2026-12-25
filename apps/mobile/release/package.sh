#!/usr/bin/env bash
# Prepares a store input for one platform. It signs and uploads nothing.
#
#   EXACT_CHECKOUT=~/Developer/exact release/package.sh android|ios [--rehearsal]
#
# The result goes to $OUT (default ~/koompi-remote-release)/<version>-<build>-<platform>.
# Next, `exact release` signs it: see README.md, "Release".
set -euo pipefail
cd "$(dirname "$0")/.."

platform=${1:-}
mode=${2:-}
case $platform in android | ios) ;; *) echo "usage: release/package.sh android|ios [--rehearsal]" >&2; exit 2 ;; esac
case $mode in "" | --rehearsal) ;; *) echo "unknown option: $mode" >&2; exit 2 ;; esac
exact_checkout=${EXACT_CHECKOUT:?set it to your clone of github.com/expo/exact}

fail() { echo "error: $*" >&2; exit 1; }
field() { python3 -c 'import json,sys; d=json.load(open("app.json")); print(eval(sys.argv[1], {"d": d}))' "$1"; }

# The same toolchain every time, the one this app was tested with.
want=$(cat release/EXACT_REVISION)
have=$(git -C "$exact_checkout" rev-parse HEAD)
[ "$want" = "$have" ] || fail "Exact is at $have; release/EXACT_REVISION says $want"

version=$(field 'd["app"]["version"]')
if [ "$platform" = ios ]; then
  build=$(field 'd["host"]["ios"].get("buildNumber", d["app"]["buildNumber"])')
else
  build=$(field 'd["host"]["android"]["buildNumber"]')
fi
workspace=$(sed -n 's/^version = "\(.*\)"/\1/p' ../../Cargo.toml | head -1)
[ "$version" = "$workspace" ] || fail "app.json says $version, Cargo.toml says $workspace"
# Both stores ask for it, and Apple wants it inside the app too (Settings, About).
[ -n "$mode" ] || [ -n "$(field 'd.get("privacy_policy", "")')" ] || fail "app.json needs \"privacy_policy\": the https address of the privacy policy"
[ -n "$mode" ] || [ -z "$(git status --porcelain -- ../..)" ] || fail "commit your changes first, so the release has a known source"

out=${OUT:-$HOME/koompi-remote-release}/$version-$build-$platform${mode:+-rehearsal}
[ ! -e "$out" ] || fail "$out exists; raise the build number or remove it"
mkdir -p "$(dirname "$out")"

bun text/build.ts --check
exact check "$platform"
exact test
native/build.sh "$platform"

args=("$platform" "$PWD" --version "$version" --build-number "$build" --out "$out" --icon "$PWD/assets/brand/icon.png")
[ "$platform" = android ] || args+=(--privacy "$PWD/release/PrivacyInfo.xcprivacy")
[ -z "$mode" ] || args+=(--rehearsal)
(cd "$exact_checkout" && python3 -B toolchain/mobile_worker.py "${args[@]}")
if [ "$platform" = android ]; then release/check-android.sh "$out/base.zip"; fi

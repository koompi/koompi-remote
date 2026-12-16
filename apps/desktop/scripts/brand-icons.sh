#!/usr/bin/env bash
# The desktop app's native icons from src/assets/brand (run after scripts/brand.py, from apps/desktop).
# One design at every size: the white KOOMPI star on KOOMPI Remote's orange tile. macOS uses
# Apple's icon grid. Needs: pnpm (Tauri CLI), ImageMagick, iconutil.
set -euo pipefail
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
render() { pnpm -s tauri icon "src/assets/brand/$1.svg" -o "$work/$1" >/dev/null 2>&1; }
for v in koompi-remote-icon koompi-remote-icon-macos; do render "$v"; done
full=$work/koompi-remote-icon/icon.png mac=$work/koompi-remote-icon-macos/icon.png
# PNG32: Tauri needs RGBA; at small sizes ImageMagick would otherwise write a palette PNG.
px() { magick "$1" -filter Lanczos -resize "$2x$2" "PNG32:$3"; }

# Windows .ico: 16, 24, 32, 48, 64, 256.
for s in 16 24 32 48 64 256; do px "$full" $s "$work/ico-$s.png"; done
magick "$work"/ico-{16,24,32,48,64,256}.png "$work/icon.ico"

# macOS .icns, on Apple's grid.
set_dir=$work/icon.iconset; mkdir -p "$set_dir"
for s in 16 32 128 256 512; do px "$mac" $s "$set_dir/icon_${s}x${s}.png"; px "$mac" $((s * 2)) "$set_dir/icon_${s}x${s}@2x.png"; done
iconutil -c icns "$set_dir" -o "$work/icon.icns"

for f in src-tauri/icons/*; do
  name=$(basename "$f")
  case $name in
    icon.icns | icon.ico) cp "$work/$name" "$f" ;;
    icon.png) cp "$full" "$f" ;;
    *) size=$(magick identify -format %w "$f"); px "$full" "$size" "$f" ;;
  esac
done
echo "icons written to src-tauri/icons"

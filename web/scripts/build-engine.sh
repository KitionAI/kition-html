#!/usr/bin/env bash
set -euo pipefail
kit_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
bash "$kit_root/tools/build-wasm.sh"
mkdir -p "$kit_root/web/public/engine" "$kit_root/web/public/fonts"
cp -R "$kit_root/engine/." "$kit_root/web/public/engine/"
cp "$kit_root/conformance/assets/Inter-Variable.ttf" "$kit_root/web/public/fonts/"
cp "$kit_root/conformance/assets/Inter-OFL.txt" "$kit_root/web/public/fonts/"
# The faces of Chinese and Japanese, then Korean, which Inter lacks: from the kition-fonts checkout
# next to the repository (or KITION_FONTS_DIR). The editor hands them to the engine only once a page
# draws such text (web/src/fonts.ts).
fonts="${KITION_FONTS_DIR:-$kit_root/../kition-fonts}/fonts"
cp "$fonts/droid-sans-fallback/DroidSansFallbackFull.ttf" "$kit_root/web/public/fonts/"
cp "$fonts/droid-sans-fallback/NOTICE" "$kit_root/web/public/fonts/DroidSansFallback-NOTICE.txt"
cp "$fonts/nanum-gothic/NanumGothic-Regular.ttf" "$kit_root/web/public/fonts/"
cp "$fonts/nanum-gothic/OFL.txt" "$kit_root/web/public/fonts/NanumGothic-OFL.txt"

#!/usr/bin/env bash
set -euo pipefail
kit_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
bash "$kit_root/tools/build-wasm.sh"
mkdir -p "$kit_root/web/public/engine"
cp -R "$kit_root/engine/." "$kit_root/web/public/engine/"
# The files the kit brings that are not in the engine (kit.json `resources`), and their lock, where a
# page reads them that no host keeps them for. The engine asks for Inter and for the font a page's text
# needs besides (crates/kition-html-engine/src/package.rs).
node "${KITION_BASE_DIR:-$kit_root/../kition-base}/tools/resources.mjs" folder --kit "$kit_root" --out "$kit_root/web/public"

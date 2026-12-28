# Shared WASM engine

The SDK uses `kition_kit::KitDocument` and `export_kit_document!`. The engine
contract includes source replacement, undo/redo, exact box-mean downsampling,
PNG snapshots, diagnostics, and saving that stays dirty until `markSaved()`.
Fonts and other resource bytes are supplied explicitly through `setResource`, and the bytes of
an asset the page names (`kition-asset:<sha256>`) through `setAsset`.
The browser binding belongs in a Worker.

```sh
rustup toolchain install 1.95.0
rustup target add wasm32-unknown-unknown --toolchain 1.95.0
# Install wasm-bindgen-cli 0.2.129 to a tools directory, or use its release binary.
cargo install wasm-bindgen-cli --version 0.2.129 --locked --root target/tools
WASM_BINDGEN="$PWD/target/tools/bin/wasm-bindgen" bash tools/build-wasm.sh
bash tools/check-sdk.sh
node tools/check-javascript.mjs        # pnpm test:javascript:wasm
node tools/check-raster-size-wasm.mjs
```

`tools/check-javascript.mjs` runs the built engine directly: scripts, modules, events and the
Canvas 2D and `<select>` expected values in `conformance/`
([conformance/README.md](../../conformance/README.md)). `tools/check-raster-size-wasm.mjs` checks
that text keeps its raster size across device scales.

`tools/check-sdk.sh` uses the adjacent `kition-base` checkout; override
`KITION_BASE_DIR` when necessary. Rust 1.95 is required by that SDK. The native
executable also requires Rust 1.95 for its headless KHP server. If Cargo is configured to use a
different compiler, set `RUSTC` to the result of `rustup which --toolchain 1.95.0
rustc` when testing the SDK; the WASM build script does this automatically.

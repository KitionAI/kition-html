# Kition HTML architecture

How Kition HTML is built today. This describes the code on `main`, not plans; plans live in
[roadmap.md](roadmap.md).

## Workspace

| Path | Crate | What it does |
|---|---|---|
| `crates/kition-html-engine` | `kition-html-engine` | The renderer: parses the page, lays it out and paints it, and runs its JavaScript in Boa |
| `crates/kition-html-kit` | `kition-html-kit` | The shared engine behind kition-sdk's `KitDocument` contract, built to WebAssembly for the editor |
| `apps/kition-html` | `kition-html` | The native executable: `render`, `preview`, and the headless executable a host runs with `--kition-kit` |
| `vendor/` | | Modified copies of upstream crates ([vendor/README.md](../vendor/README.md)) |

This kit keeps its native executable in `apps/kition-html` and its WASM engine in
`crates/kition-html-kit`, where other kits use `bindings/headless` and `bindings/wasm`.

## Rendering

The renderer uses Blitz and Vello CPU. It needs no browser executable, browser window, GPU,
network access, or operating-system fonts at runtime. JavaScript runs in Boa against the same DOM
on native and WASM. Browser APIs, glyph rasterization and curve coverage are incomplete. The
expected values the engine tests read are described in
[conformance/README.md](../conformance/README.md).

## The document

The engine contract is 2: the page is a KDM replica, schema `kit.html` v1 in
[model/schema.json](../crates/kition-html-kit/model/schema.json). The editor (`web/`) draws on
`@kition/sdk/editor` and runs the WebAssembly engine in a Worker; files go only through the host.

## Guides

- [Native rendering](features/native-rendering.md): the `kition-html` executable renders a page
  to PNG (`render`) or previews it in a terminal (`preview`), with a bundled Inter font and no file
  or network access beyond the page and its asset directory.
- [Shared WASM engine](features/wasm-engine.md): the `KitDocument` engine contract and the
  WebAssembly build (`tools/build-wasm.sh`, `tools/check-sdk.sh`).
- [Editor and Kition integration](features/editor.md): the editor in `web/`, building it into a
  Kition checkout, the headless Kit Harness Protocol server, and the `layer: eval` cases.
- [JavaScript preview](features/javascript.md): what runs in Boa, its resource and execution
  limits, and the supported page, Canvas 2D and form-control APIs.

# Developing Kition HTML

How to find your way around the repository, build HTML from source, and run its checks. To use
HTML in your own app, start with the [README](../README.md).

## Repository layout

| Path | What |
|---|---|
| `crates/` | The engine (Rust): `kition-html-engine` (the renderer, with JavaScript in Boa) and `kition-html-kit` (the shared WASM engine behind the `KitDocument` contract) |
| `apps/` | `kition-html`: the native executable (`render`, `preview`, and the headless KHP server) |
| `web/` | The kit's editor on `@kition/sdk/editor` |
| `vendor/` | Modified copies of upstream crates ([vendor/README.md](../vendor/README.md)) |
| `agent/` | The agent guide and the check catalogue |
| `conformance/` | The expected values the engine tests read, the bundled fonts, and the KHP conformance fixtures ([conformance/README.md](../conformance/README.md)) |
| `cases/` | The test cases of the feature catalogue (`features.yaml`, beside `kit.json`, the kit manifest) |
| `docs/` | This file, the architecture, gaps, roadmap, the writing format, the quality reference, attribution; `features/` (native rendering, the WASM engine, the editor, JavaScript), `parity/` (the feature comparison with Chrome) |
| `tools/` | The WASM checks, the glyph-table generator and the WebAssembly build scripts (`package.json` at the root runs the JavaScript check) |

This kit keeps its native executable in `apps/kition-html` and its WASM engine in
`crates/kition-html-kit`, where other kits use `bindings/headless` and `bindings/wasm`; how the
engine is built is in [architecture.md](architecture.md).

## Build and test

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
(cd web && pnpm install && pnpm engine)
pnpm install && pnpm test:javascript:wasm   # the WASM engine: tools/check-javascript.mjs
```

On your machine, run only the fast checks: `cargo fmt --all -- --check`, `cargo check -p
<touched crates> --all-targets`, the wasm `cargo check` and `pnpm typecheck` in `web/`. Clippy,
`cargo test --workspace` and every `test`/`test:*` script run in the kit's CI run on GitHub
(`.github/workflows/ci.yml` calls Kition's reusable kit CI); a change is done when the CI run of
HEAD passes and HEAD is on `origin/main` (Kition's `scripts/kit-ci.sh` `push`, `wait`, `land`;
[quality.md](quality.md)). The guides in [features/](features/) (listed in
[architecture.md](architecture.md#guides)) describe the native renderer, the WebAssembly build,
the editor and the JavaScript preview.

By default `pnpm install` in `web/` installs the published `@kition/sdk` and `@kition/tessera`
from npm, at the versions the committed `web/pnpm-lock.yaml` pins, so the editor needs no other
checkout. `web/package.json` names them as npm aliases of the rehearsal copies
(`npm:@kitionstage/sdk@...`, `npm:@kitionstage/tessera@...`), so the code imports the final names. To work against local checkouts instead, run
`KITION_LINK=1 pnpm install` in `web/`: `web/.pnpmfile.cjs` then links `@kition/sdk` from the
kition-sdk checkout next to this repository (`packages/sdk`, or the checkout `KITION_SDK` names)
and `@kition/tessera` from the kition-tessera checkout (`packages`, or `KITION_TESSERA`),
each one whose package is there. Both packages' exports point at their `dist/`, so build them
first (`pnpm --filter @kition/sdk build` in kition-sdk, `pnpm build` in kition-tessera's
`packages`). The linked install rewrites `web/pnpm-lock.yaml`; do not commit that lockfile.

`pnpm engine` in `web/` runs `web/scripts/build-engine.sh`: it runs `tools/build-wasm.sh`, which
builds the WebAssembly engine (`crates/kition-html-kit`) into `engine/` and needs wasm-bindgen-cli
0.2.129 (set `WASM_BINDGEN` to that executable; without one it downloads it), then copies `engine/`
to `web/public/engine/` and the Inter font to `web/public/fonts/`; [features/wasm-engine.md](features/wasm-engine.md) describes
building and checking it. `pnpm dev` in `web/` serves the editor in
the development host (`web/dev.html`).

### Render a page from the command line

The native executable renders a page to a PNG, or previews it in the terminal:

```sh
cargo build --locked -p kition-html
target/debug/kition-html render conformance/basic.html \
  --assets conformance/assets --width 640 --height 480 --output preview.png
target/debug/kition-html preview conformance/basic.html \
  --assets conformance/assets --columns 100 --max-rows 40
```

### The headless executable and MCP

Launched with `--kition-kit`, `kition-html` is the kit's headless executable (`headless` in
`kit.json`); it speaks the Kit Process Protocol to a host. `kition mcp`, the MCP server of the
`kition` command line, is such a host: it serves the kit's tools (`html_create`, `html_inspect`,
`html_commands`, `html_run`, `html_check`) to any MCP client over stdio. `--kit` gives it your
build instead of the kit store's:

```sh
cargo build --release -p kition-html                   # target/release/kition-html
npm install -g @kition/cli                             # the kition command
kition mcp --workspace <folder> --kit <kition-html>/target/release/kition-html
```

[agent/guide.md](../agent/guide.md) explains the tools; [writing-format.md](writing-format.md)
lists the commands.

## Take the README pictures

The pictures under `assets/readme/` are taken by `web/scripts/readme-shots.mjs`. It follows the
rules of kition-sdk's shared runner (`tools/readme-shots`) but does not use it: that runner takes
Playwright from `web/node_modules`, and this repository installs `@playwright/test` at its root.
The script opens the showcase sample `bakery-newsletter-email` from a
[kition-showcase](https://github.com/KitionAI/kition-showcase) checkout next to this repository
(or the one `KITION_SHOWCASE` names) in the development host, in Classic display mode at
1440 × 900 and device scale 2, and changes it only through the editor (see-2 plays an agent's edit
through the host's `ai/run`, as Kition's agent edits an open file). With the engine built in
`web/public/engine/`, the root's and `web/`'s dependencies installed, and no HTTP proxy set:

```sh
node web/scripts/readme-shots.mjs              # hero, see-1 … see-4
node web/scripts/readme-shots.mjs see-3        # only the named ones
```

`CHROME` names a Chrome or Chromium executable to use instead of Playwright's. When `pngquant` is
installed the script shrinks each picture with `--quality 70-90` (a README picture is at most
400 KB). `made-1.png` … `made-4.png` are copies of showcase samples' `thumb.png`.

## Publish

The kit is published on npm: `@kition/html` (the editor package, the `html-ui/` folder with
the editor, the engine and the fonts) and `@kition/html-<platform>` (`kit.json` and the headless
executable `kition-html`, for darwin-arm64, darwin-x64, linux-arm64, linux-x64 and win32-x64). The
packages are built on GitHub, never on a developer machine: the Package workflow
(`.github/workflows/package.yml`, which calls Kition's reusable `kit-package.yml`) builds the
commit it is started on, `gh workflow run package.yml -R KitionAI/kition-html`, and publishes the
packages npm does not have yet for the `version` in `kit.json`. A version is published once: bump
`version` in `kit.json` to publish a change.

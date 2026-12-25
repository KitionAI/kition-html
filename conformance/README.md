# Conformance

This folder holds the expected values the engine tests read, the fonts those tests and the editor
use, and the Kit Harness Protocol conformance fixtures.

## Fonts

Inter, Lora and JetBrains Mono in `assets/` are copied from Kition's font repository, with their
licenses. The engine bundles Inter, the editor's build copies it into `web/public/resources/fonts/`, and the
engine tests supply all three as page resources; system font discovery is disabled in Rust.

## Expected values

These files hold the expected results of Canvas 2D and `<select>` behavior. The native engine tests
(`crates/kition-html-engine/tests/`) and the WASM check `tools/check-javascript.mjs` (the root
`pnpm test:javascript:wasm`) read them; never rewrite them to make a test pass.

| File | Entries | What it expects | Native test |
|---|---:|---|---|
| `canvas-kerning-cases.json` | 15 | `fontKerning` validation and context resets | `javascript_canvas_kerning.rs` |
| `canvas-kerning-metrics.json` | 72 | `measureText` widths of four strings in three fonts at 8 to 48 px, with kerning `auto`, `normal` and `none`, within 1/64 CSS px | `javascript_canvas_kerning.rs` |
| `canvas-spacing-cases.json` | 24 | `letterSpacing` and `wordSpacing` state | `javascript_canvas_spacing.rs` |
| `canvas-spacing-grammar.json` | 62 | the serialized value of each CSS dimension assigned to both properties | `javascript_canvas_spacing.rs` |
| `canvas-spacing-metrics.json` | 288 | widths of 16 texts in three fonts with six spacing configurations, within 0.001 CSS px | `javascript_canvas_spacing.rs` |
| `canvas-text-coercion-cases.json` | 16 | conversion order of `font`, `fontKerning`, `letterSpacing` and `wordSpacing`, including bitmap resets from conversion callbacks | `javascript_canvas_text_coercion.rs` |
| `canvas-text-arguments-cases.json` | 29 | text method argument counts, conversion order, Symbol/BigInt rejection, nonfinite inputs and bitmap resets during conversion | `javascript_canvas_text_arguments.rs` |
| `canvas-numeric-cases.json` | 47 | the rectangle and basic transform methods: missing arguments, BigInt coordinates, receiver checks, conversion and exception order, overridden methods, extra arguments | `javascript_canvas_numeric.rs` |
| `canvas-state-cases.json` | 46 | numeric state and dash sequences: conversion order and invalid values | `javascript_canvas_state.rs` |
| `select-state-cases.json` | 24 | option-state traces while options move, are removed or change selection | `select_state.rs` |

Unicode texts are written as named code-point arrays. Inter at intermediate optical sizes still has
fractional advance errors, font-relative spacing after font changes and ideographic units are
partial, and default-font differences remain.

`node tools/check-raster-size-wasm.mjs` checks, in the built WASM engine (`pnpm engine` in `web/`),
that text keeps its raster size: 24 Canvas size/scale pairs and 24 DOM DPR/raster-size pairs in Lora
and JetBrains Mono, which have no optical-size axis.

## Kit Harness Protocol fixtures

`basic.html` (no diagnostics), `edit.json` (steps that change it), one `check-<code>.html` per
check code and the `expected/` previews of `basic` are the fixtures kition-sdk's conformance run
reads (`crates/kition-html-kit/src/conformance.rs` writes them). Cases refer to them with
`repo:conformance/...`. Render one with the native executable:

```sh
cargo build --locked -p kition-html
target/debug/kition-html render conformance/basic.html \
  --assets conformance/assets --width 640 --height 480 --output preview.png
```

## Pages

`pages/` holds four small pages written for the tests (a bakery menu, a club newsletter, a trail
status page with a script, a sign-up form with a script): the corpus the agent tests of
`apps/kition-html/tests/one_way.rs` read, write back, edit with `basis` and save unchanged. They
are the project's own, under the repository's licence.

## Other tools

`python3 tools/generate-glyph-coverage.py [--check]` writes the grayscale glyph coverage tables
`vendor/vello_cpu/src/glyph_gamma_tables.rs`.

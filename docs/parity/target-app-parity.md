# Parity with Chrome

> **Target:** Chrome

Kition HTML renders a page with its own Rust engine (Blitz, Stylo, Parley and Vello CPU; see
[vendor/README.md](../../vendor/README.md)) and runs its scripts in Boa. This page compares what the
kit has with what a page can use in Chrome.

## Catalogue

[features.yaml](../../features.yaml) has fourteen features for version 0.2.2026122601 (`kit.json`). Twelve
are `has`: the four agent features (observe, act, recover, P0; converse, P1), the page as a KDM
KDM state, the page's history kept with the host, editing the page's HTML with undo, save and reopen
(P0), scrolling the preview, the display modes, the document id a host reads, the faces text draws
in, and inline elements' margins, borders and paddings. Two are `partial`: an agent's drafts in the
editor, and clicking and advancing time on the rendered page. Beyond those two rendering entries, rendering is covered by the
engine tests ([conformance/README.md](../../conformance/README.md) lists their expected values).

## Known differences

Recorded in [javascript.md](../features/javascript.md): specialized number, date and colour input controls are
partial; select popups and listboxes are not implemented; native control antialiasing,
indeterminate animation, custom control pseudo-elements and vertical fieldsets are incomplete.
Browser APIs are incomplete.

Rendering: glyph rasterization, curve coverage and rounding are incomplete; intrinsic-size
overrides, style containment and broader container-query behavior; broader table intrinsic
constraints, border conflict resolution and caption behavior; upright and mixed-script vertical
writing and broader bidi and counter behavior; Shadow DOM and full form interaction; Canvas 2D
patterns, shadows, filters and export. Unsupported filter chains and backdrop filters are reported
as diagnostics.

The ranked list is [gaps.md](../gaps.md).

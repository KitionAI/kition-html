# Gaps

> **Target:** Chrome (see [target-app-parity.md](parity/target-app-parity.md))

Known shortfalls, one entry each, from the [README](../README.md), [the parity page](parity/target-app-parity.md)
and the kit's feature catalogue. Update the entry in the same change that closes or changes it.

## G1 Pixel fidelity

Glyph rasterization, curve coverage and rounding are incomplete, and so are parts of tables,
vertical writing and Canvas 2D ([target-app-parity.md](parity/target-app-parity.md)), so a page
does not always look exactly as in a browser.

## G2 Form controls

Specialized number, date and colour input controls are partial; select popups and listboxes are
not implemented; native control antialiasing, indeterminate animation, custom control
pseudo-elements and vertical fieldsets are incomplete.

## G3 Browser APIs

The JavaScript environment (Boa against the kit's DOM) implements part of the browser APIs; pages
that need the rest do not run as in a browser.

## G4 Rendering and scripting are catalogued only in part

[features.yaml](../features.yaml) has two rendering entries (the faces text draws in, and inline
elements' margins, borders and paddings) and one for clicking and advancing time on the page
(`html.page.interact`, partial). The rest of rendering and scripting has no feature entries,
statuses or gating tests of its own; the engine tests cover them.

## G5 Drafts and undo history

An agent's draft merges only when the person did not edit the page meanwhile, and the editor has no
draft or version panel of its own (`html.collab.drafts`, partial). Undo steps live in the session,
so after a reload or an outside change the page opens with no undo history
(`html.collab.host-history`).

## G6 Comments sit at points of the page

A comment thread is anchored to a point of the rendered page, not to an element or to a range of
the source, so it does not follow the content when the source changes (`html.review.comments`).

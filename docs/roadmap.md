# Roadmap

> **Target:** Chrome (see [target-app-parity.md](parity/target-app-parity.md))

## Where it stands

- Version 0.2.2026122601 (`kit.json`), KHP level `agent-ready`, engine contract 2: the page is a KDM state, so
  KDM states exchange changes in order and undo is per person and per agent. One command edits the
  page: `file.setSource` writes the source as one undo step ([writing-format.md](writing-format.md)).
- Fourteen catalogued features in [features.yaml](../features.yaml): twelve `has`, and two
  `partial` (an agent's drafts in the editor, and clicking and advancing time on the rendered
  page); what rendering has and lacks is in [target-app-parity.md](parity/target-app-parity.md).

## Next

1. Close the pixel differences: glyph rasterization, curve coverage and rounding (gap G1).
2. Finish the form controls (G2) and the browser APIs pages depend on (G3).
3. Catalogue more of rendering and scripting as features with gating tests (G4).

# Editor and Kition integration

The self-contained editor in `web/` uses `@kition/base/editor` and renders
HTML/CSS/JavaScript in a Web Worker. It edits source, previews the engine's raster, reports
rendering diagnostics, and shares undo/redo, save (it saves itself a moment after each change),
read-only handling, comments, and on-disk conflict detection with other kits. Comment threads
sit at points of the rendered page, with pins over the preview; the host keeps each person's
view of the page (its camera), never in the file ([architecture](../architecture.md)). HTML source is UTF-8, limited to
8 MiB (a larger page is refused as `too-large`), and may be empty; nonempty source must have markup in it,
which text may stand before. Null characters are rejected.
The preview shows the page to the end of its content; a page taller than its 480 pixel viewport
opens at its top and scrolls. JavaScript executes inside the engine Worker. Nothing the page asks for
is fetched from the network. Files the page
links in its own folder or below it (`<img src="photo.jpg">`, a stylesheet, a script, a font, a CSS
`url()`) are read from the workspace through the host and shown (`web/src/pageFiles.ts`); a
reference above the page's folder (`../`), from a root (`/x.png`) or to another address is never
read. Resources the preview does not have appear in diagnostics. The source panel has no limit of
its own: a change the kit refuses is reported, and the panel shows the page as it is.

The editor installs the published `@kition/*` packages from npm;
[Build and test](../development.md#build-and-test) in the development guide describes the install
and the `KITION_LINK=1` opt-in for a kition-base checkout.

From an adjacent Kition checkout, build and open it locally:

```sh
pnpm --dir ../kition-html/web install --frozen-lockfile
bash scripts/build-kit-ui.sh html
make kit-dev
```

Kition's New menu includes HTML when this package is built. It creates
`Untitled HTML.html` with the Worker engine and writes through
`PUT /v1/kits/files`; `.html` and `.htm` open in the kit's own editor in
`KitFrame`. The native `kition-html` also serves the headless Kit Harness Protocol
when launched with `--kition-kit`, preserving its `render` and `preview` CLI
commands. Agent tools use the same `file.setSource`, undo/redo, and diagnostics.

Kition's `kits/kits.lock.json` pins the published package, and Kition's `kits/modules.json` lists
the kit as optional. The page is a KDM state (`capabilities: ["kdm"]` in `kit.json`): its
source is one text field, changes are exchanged in order, and undo is per person and agent. An
agent's draft is compared, merged and restored through the host (`agent.drafts`); the kit's
object model is one page object with its source, and the comment threads by id
(`agent.objectModel` is true: `html_query` reads them), so an agent edits the source. The manifest
checker verifies structural platform levels; headless conformance and engine
contract tests separately verify behavior. Rendering compatibility remains
experimental; what it has and lacks is in [the parity page](../parity/target-app-parity.md).

## Eval cases

`cases/html.agent.*` are `layer: eval` cases (docs/quality.md): a real model edits a page through the
kits' MCP server, judged from the file it leaves. This repository has no xtask, so they run through
kition-base's runner from the checkout beside this one; only a maintainer starts a real run,
never a hook, CI or an agent on its own:

```sh
node ../kition-base/tools/eval-cases.mjs --repo . --list
node ../kition-base/tools/eval-cases.mjs --repo . --dry-run   # no model: the cases and their solutions
```

The inputs are copies of `conformance/basic.html` and `conformance/check-resource-unavailable.html`.

Unsupported features must remain visible in diagnostics.

Dependencies: [Blitz](https://github.com/DioxusLabs/blitz),
[AnyRender](https://github.com/linebender/anyrender), and
[Kition Base](https://github.com/KitionPkg/kition-base).

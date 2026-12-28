# Kition HTML architecture

How Kition HTML is built today. This describes the code on `main`, not plans; plans live in
[roadmap.md](roadmap.md).

## Workspace

| Path | Crate | What it does |
|---|---|---|
| `crates/kition-html-engine` | `kition-html-engine` | The renderer: parses the page, lays it out and paints it, and runs its JavaScript in Boa |
| `crates/kition-html-kit` | `kition-html-kit` | The shared engine behind kition-base's `KitDocument` contract, built to WebAssembly for the editor |
| `apps/kition-html` | `kition-html` | The native executable: `render`, `preview`, and the headless executable a host runs with `--kition-kit` |
| `vendor/` | | Modified copies of upstream crates ([vendor/README.md](../vendor/README.md)) |

This kit keeps its native executable in `apps/kition-html` and its WASM engine in
`crates/kition-html-kit`, where other kits use `bindings/headless` and `bindings/wasm`.

## Rendering

The renderer uses Blitz and Vello CPU. It needs no browser executable, browser window, GPU,
network access, or operating-system fonts at runtime; it draws with the computer's fonts when its host
lends them (below). JavaScript runs in Boa against the same DOM
on native and WASM. Browser APIs, glyph rasterization and curve coverage are incomplete. The
expected values the engine tests read are described in
[conformance/README.md](../conformance/README.md).

A page is laid out in its viewport, 640 x 480 CSS pixels (`100vh` is 480), and drawn as large as its
content: the kit's `width` and `height` are the page's to its end, at least the viewport
(`crates/kition-html-kit/src/view.rs`), up to 200,000 CSS pixels a side. A page no larger than its
viewport is drawn once at the zoom asked for and kept until it changes. Of a larger one only the part
looked at is drawn (the engine's `area_frame`), so its length does not set what a view costs. A host
that sets a viewport itself (`setViewport`) is shown that viewport. The MP4 (`src/movie.rs`) shows the
page to its end, at most 1920 x 2880 CSS pixels. A movie is made in one call that nothing can stop, so
its pictures have at most 600 million pixels together: a larger page has a shorter movie. The engine
says how many pictures the page's movie may have (`moviePictures`), and the export dialog offers no
longer or faster one (`web/src/movieFields.ts`). It counts by the page as the movie lays it out: at its
start, with the fonts that came and the files handed over for the movie. The editor asks again when a font
came, and when an export has read the movie's files.

The fonts are files the kit brings (`resources.lock.json`), in neither the engine nor the executable.
Every page asks for Inter. When a page's source, or a file it loads, has a character Inter lacks, the
engine names the font file that has it (`packageResources`, the platform's rule E9c;
`crates/kition-html-engine/src/package.rs`), and the editor or the executable gives it that one: Droid
Sans Fallback (Chinese and Japanese), else Nanum Gothic (Korean).

The fonts installed on the computer come only from the host, which lends them (the platform's rule E9b;
`crates/kition-html-engine/src/lent.rs`). Once the host said which families it has, the kit lays the page
out and names those its text needs (`font_families`): for each text the first family of its
`font-family` list that the host has, and the next one only for characters the ones before it lack, a
generic family among them. What every family of the list lacks is drawn by the sans-serif (Inter), which
also stands for a generic family without a face of its own, then by the kit's Chinese, Japanese and Korean
faces, also when a generic family stands before the last name. The document keeps how its text is set for
that (`vendor/blitz-dom/src/text_fonts.rs`): HTML text, SVG text, and text a script wrote on a canvas. A
family's name is the same whatever its case, in SVG text too. A lent font draws only text that names its
family, so a page looks the same whatever was open before it.

Of several fonts with one name, the page's own goes first, then the lent one, then the kit's. That holds
whenever the page's comes: an `@font-face` rule a script adds to a page that is open takes the place of the
lent font or the kit's of that name at once, in every weight and style. What the page's font lacks is not
looked for in the one it replaced: a weight is made from the faces it has, and a character it lacks is
drawn by the next family of the text. The generic families and the fallback for Chinese, Japanese and
Korean do not change with it, even when the kit's Inter serves them and the page's font is called Inter.

When a font came the page is laid out again from its start, so that its scripts measure its text in that
font. One that a click changed since stays as it is, and its HTML text is set in the new font in place; so
does one whose scripts only ran on, when the font is a lent one, asked for text they brought up. When an SVG
image or a canvas has text to set in the new font, such a page starts again too: both keep the font they were
drawn with, and only the page's scripts can draw a canvas again. An export names the fonts of the
text its movie shows (`command_fonts`), which the preview may not have come to yet: the page is run through
the movie's length once before it is drawn, as it is for the files it asks for.

## The document

The engine contract is 2: the page is a KDM state, schema `kit.html` v1 in
[model/schema.json](../crates/kition-html-kit/model/schema.json). The editor (`web/`) draws on
`@kition/base/editor` and runs the WebAssembly engine in a Worker; files go only through the host.
The preview places the page's folder at `/cases/`: the engine answers the files of that folder it
asked for and lacks (`missingResources`), and the editor reads each from the workspace (`host/read`,
relative to the page's folder, never above it) and hands it back (`setResource`); the bytes live
only in the open page's engine (`web/src/pageFiles.ts`). Assets the page names
(`kition-asset:<sha256>`, below) go the same way: the engine answers the ones it lacks
(`missingAssets`), the editor reads each from the host's asset store (`asset.get`) and hands it
back (`setAsset`). The headless executable reads no linked file and no asset.

## Stored values

- The file is the page's HTML text (`.html`, `.htm`, UTF-8), as the person or the agent wrote it:
  a text format, so `KitModel`'s container rules (M25 to M27) do not apply, and the kit writes no
  JSON of its own into it.
- The document is one `Page` object whose `source` text is the whole file (schema `kit.html` v1,
  lower camelCase); the DOM, CSS boxes and their order all come from that text, so the KDM state has
  no child objects.
- Bytes the host keeps (a picture, a font, a stylesheet or a script added in another Kition
  document or by an agent) are named by the bare URL `kition-asset:<sha256>` (`KitModel` M30) in
  the page's own link syntax: `<img src="kition-asset:…">`, `href`, CSS `url(kition-asset:…)`,
  an `@font-face` `src`. The page never holds such bytes. The renderer resolves such a URL only to
  the bytes of that asset that the editor handed over, never to a path or the network: exactly
  `kition-asset:` and 64 lower-case hexadecimal characters, no query or fragment, and `setAsset`
  refuses bytes that do not hash to the reference. An asset the host does not hold is reported as
  `html.resource-unavailable`, like a missing file; a malformed reference is never resolved. The
  kit has no command or editor gesture that adds bytes (a page is edited as text only), so it
  never calls `asset.put`.
- Another file of the workspace stays an ordinary relative link of HTML (`pics/photo.png`,
  `style.css`), read beside the page as above. The kit does not list `links` in `kit.json` nor
  answer `linksOf()` or `link.retarget` (KitLinks LK1, LK2) yet, so a host's link index does not
  hold a page's links.
- Comment threads (the shared `CommentThread` and `Comment` types) live beside the file, never in
  the HTML: their home is the document's comments part (`comments.json`), kept with the KDM state
  (Comments, below).

## Guides

- [Native rendering](features/native-rendering.md): the `kition-html` executable renders a page
  to PNG (`render`) or previews it in a terminal (`preview`), with the kit's fonts and no other file
  or network access beyond the page and its asset directory.
- [Shared WASM engine](features/wasm-engine.md): the `KitDocument` engine contract and the
  WebAssembly build (`tools/build-wasm.sh`, `tools/check-sdk.sh`).
- [Editor and Kition integration](features/editor.md): the editor in `web/`, building it into a
  Kition checkout, the headless Kit Harness Protocol server, and the `layer: eval` cases.
- [JavaScript preview](features/javascript.md): what runs in Boa, its resource and execution
  limits, and the supported page, Canvas 2D and form-control APIs.

## The person's view

The page and the preview's camera (`{ v: 1, page: "page", camera: { x, y, zoom } }`, the view's
top-left corner in CSS pixels) are kept by the host per person and device (capability
`view-state`), never in the file (`web/src/viewState.ts`). They are read when the page opens,
once the preview has its first view, with the camera kept to the page; and written a second after
the view rests, when the page goes away, and with each save. A read-only person's view is kept too.

## Comments

Comment threads use the shared `CommentThread` and `Comment` types of the schema and kition-base's
comment commands (`kition_kit::comments`): `comment.list`, `comment.add`, `comment.reply`,
`comment.edit`, `comment.resolve`, `comment.move` and `comment.delete`, which name a thread
`thread:<id>` and a comment `comment:<id>` (the schema's tool ids, so receipts and conflicts name
them the same way). The kit gives only the anchor (`crates/kition-html-kit/src/comments.rs`),
written as `comment.list` reads it, in two forms: a point of the rendered page, `{ page: "page",
point: { x, y }, quote?, label? }` in CSS pixels from its top-left corner (as `preview.click` takes
them), `quote` the text of the element there; and a range of the source, `{ ids: ["page"], field:
"source", range: { start, end }, quote?, label? }` in characters of the source (as `edit.find`
counts them), `quote` its text when the thread was made. The catalogue offers agents the point;
the editor writes both, for what a person points at. A range follows the source's edits in the
same transaction (`write_source` calls `comments::follow_source`, so an undo takes both back):
an edit before it moves it, typing inside it widens it, deleting in it narrows it, and once all
its text is gone it is empty and the thread is `orphaned`, kept with its quote. A point names no
element that lasts: the model holds the source text only, and the preview's elements are made
again from it on every change, so a thread at a point stays at that point when the page changes.
Threads live beside the source, never in the HTML file: `kit.json` declares `.html` and `.htm` in
`collaboration.comments.home`, so the editor writes the document's comments part (`comments.json`,
Kit UI protocol UI-R8) with `role: "home"` together with the KDM state, and on opening the engine
brings the KDM state's threads in line with it (`reconcileComments`), which is no edit. A new comment
makes the page dirty so that its save writes them. A comment is written as its caller and keeps the people it
mentions (`mentions`, KitCommon CM-C13); who may change or delete it is KitCommon CM-C12's one rule,
by the session's comment role (`KitSession::comment_caller`): its author changes its text, one who
may edit deletes any comment, a commenter only their own. Each write is one undo step of its
writer, and it leaves the preview and its scripts' state as they were.

The editor shows the frame's comments button and panel. A new thread goes on what the person
pointed at last: the text selected in the source (with only a caret, the word there), or the place
pressed on the rendered page, quoting the element there (the engine's `elementAt`, a read). With
nothing chosen, New Comment opens its field and asks for a place (`web/src/CommentPlace.tsx`): the
field says "Click to place a comment" and its Send waits until the person presses a place on the
page or selects text in the source; Escape cancels it. A thread never goes to a place nobody
pointed at. New Comment is in the panel, on
Cmd/Ctrl+Alt+M, in the right-click menus of the source and of the preview, and on the button beside
the source's selection. While the comment is written its place is marked, dashed. Each open thread
is marked where it is: a tint over its text in the source, drawn over the field from a mirror of it
(`web/src/SourceComments.tsx`), and a pin at its point over the preview
(`web/src/CommentPins.tsx`); a press on a mark shows the thread under what it is about, and a
thread selected in the panel brings the source or the preview to it. A resolved thread has no
mark, unless the person selects it in the panel while it is resolved. When a new comment's field
closes (sent, or Escape), the keyboard goes back to the source, or to the editor over the preview,
where the person was before. A person who may only comment
runs these commands on a read-only page, selecting and pressing as an editor does.

## Editing one HTML file together

The editor negotiates the UI protocol's `live-editing` capability when the host offers it and
the opened engine supports it. The host orders submissions and saves the file with its KDM state.
Opening a matching pair preserves the version and every snapshot byte. The engine exports
zero live bytes until a person edits. An outside change to a nonempty file becomes a system import.

| Operation | Scope | Duration |
| --- | --- | --- |
| Type, paste, find and replace (including all matches), undo or redo source text | None | Character edits to `Page.source` follow the ordered KDM state. |
| Replace HTML dialog | `page` | From the grant before the dialog opens until cancellation, close or completion of the command. Apply confirms the lease first: when another editor holds it now, or it expired and the host cannot be reached, nothing is written and the person is told why. |
| Explicit whole-page replacement by command or a live agent | `page` | Request before executing and release when the command settles. |
| Add a comment thread | None | A new thread is a new object. |
| Reply to, resolve, move or delete a thread (`id` is `thread:<id>`) | `thread:<id>` | One command, taken with the `comment` permission. |
| Edit or delete one comment (`id` is `comment:<id>`) | None | Only its author changes a comment's text; one who may edit deletes any, a commenter only their own (CM-C12); taken with the `comment` permission. |
| Click or advance the preview, pan, zoom, select source text | None | These are personal interactions. |

Every command that writes has a plan in `web/src/leases.ts`: the scope above, or none. While a host
coordinates leases, a command that writes and has no plan is refused with a notice; an agent's
such step takes the whole document (`*`). Nothing that writes runs unleased by omission.

The root ID is `page`. The DOM, CSS boxes, nested elements and their ordering all come from
the source. The schema has no child objects or page list. Inserting, deleting, reordering or
restyling tags in the source therefore merges as text. Removing selected characters collapses
the selection to surviving text. The source editor stays open even when all the markup is removed.
During a selection drag or IME composition the field keeps its native state. When it ends, the
editor maps the selection and applies committed input against the source the person saw. Undo and redo from
the focused source field use the same personal history as the Edit menu. A multiline
Replace HTML draft also keeps the source from when its lease was granted, so applying the
draft preserves concurrent typing outside the replacement.

Presence uses Unicode scalar offsets in `page.source`, including CR and LF as saved. The
source pane locates the page, text carets and wrapped ranges for the shared overlay. The
preview, HTML file, snapshot and rendered images contain only the page. Author history can
outline `page` in a read-only editor. HTML has no separate print-file command.

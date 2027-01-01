# JavaScript preview

Inline and supplied external classic scripts, ES modules, DOM/CSSOM mutations,
Promise jobs, load events, click listeners, timers, and requestAnimationFrame run
in Boa. The editor forwards clicks and lets the page's virtual clock follow real time:
about 30 times a second while something moves, every 100 ms at rest.
Native PNG capture includes initial scripts and the first 16 ms of timers. The
SDK exposes non-document-mutating `preview.click` and `preview.advance` commands; DOM
state persists across frames and zoom changes. Saved bytes remain the HTML source.
Changing source, resources, or viewport starts a fresh script session.

One clock drives the page. It starts at 0 with the page: `performance.now()` is its time,
`performance.timeOrigin` the date it started and `Date.now()` the two together. A
`requestAnimationFrame` callback gets the time of its frame, every 16 ms. CSS animations
and transitions run on the same clock from the page's first frame, in the preview, after
`preview.advance` and in the exported MP4, which starts its own clock at 0.

MP4 export, including its file and font discovery, runs through the time of the last picture.
For example, at 2 fps a one-second movie shows 0 and 500 ms. A timer at 501 ms is outside
that replay. The first picture shows the page after its timers of 0 ms and then the animation
callbacks it requested while loading or in one of those timers. They run at 0 ms, and a callback
requested in one of them at 16 ms.
If a script throws an uncaught exception, leaves a Promise rejection unhandled or hits a
runtime limit, export stops and reports the page time of the first error, its cause and
the affected picture's time. A handler attached before the current microtask queue drains
counts as handling a rejection. Microtasks run between callbacks, even when two timers
share a deadline. If reading an event handler runs a getter, an exception during the
lookup also stops the movie. Jobs queued by the getter run at the end of the host
event even when it returns no handler. The reported page time preserves fractional
milliseconds.

A missing script is still listed for the host to supply. A supplied script that exceeds
1 MiB or contains invalid UTF-8 stops the movie at load time. A malformed script data URL
or an invalid import map also stops the movie. After replacing the file, retry the export.

Scripts, module imports, and GET/HEAD fetches can read only supplied `https://kit.invalid`
resources and data URLs. They cannot read local files or make host network requests.
Resource text must be UTF-8 and at most 1 MiB. Each preview session has a 5,000,000
VM instruction budget, a 100,000 loop-iteration limit, and a 256 recursion limit.
Each advance runs at most 128 timer batches and about 16,000 callbacks; the timers still due run in the next
one in the preview, and a diagnostic says so. A movie advances in steps of at most 100 ms
between pictures. If a callback is still due at the step limit, export stops and reports
the first missed deadline and the affected picture. These bounds prevent tested runaway loops and microtasks;
they are not a complete memory or execution-time sandbox for every built-in.

`nomodule` scripts and non-JavaScript data blocks are skipped. Deferred external
scripts and modules follow ordinary scripts. Parsing completes before any script
runs; parser-blocking `document.write`, browser networking, Shadow DOM,
and full framework compatibility are not provided. Keyboard/text input inside
rendered pages is not yet wired into the editor. Unsupported APIs and uncaught
exceptions appear in rendering diagnostics.

After building the WASM engine, run `pnpm test:javascript:wasm` for its script,
event, timer, module, resource-isolation, and execution-limit regressions.

## Reproduce the animation interruption in #1

The Rust movie tests exercise the instruction limit without third-party scripts. For an
independent reproduction with three.js, build the web engine and its fonts, then run
the following commands from the kit root. The dependencies stay in a temporary directory.

```sh
workload=$(mktemp -d)
npm install --prefix "$workload" --ignore-scripts --no-save three@0.186.0 esbuild@0.25.12
node tools/check-movie-workload.mjs "$workload"
```

The page rotates boxes and displays the callback count without using WebGL. At 24 fps
over three seconds, 20 meshes with world matrix updates produce an MP4. With 200, the
37th callback exhausts the current instruction budget at 576 ms. The first affected
picture is at 583 ms. Omitting the matrix updates moves those times to 2512 ms and
2542 ms. These times depend on the pinned packages, bundling options and VM budget.

## Additional page APIs

Events support capture, bubbling, cancelation, once/passive listeners, inline handlers,
MouseEvent/CustomEvent, standalone EventTarget subclasses, and AbortSignal listener
removal. AbortController supports reasons, throwIfAborted, any, and virtual-time
timeouts. Dispatch fields are readonly, composedPath retains the dispatch path,
and ErrorEvent supports legacy window.onerror. Supplied-resource fetches and
response body reads honor abort signals. Live DOM collections track subsequent mutations. Form properties retain live
values separately from default HTML; checkbox/radio/label activation and form
reset follow cancelable events. Disabled fieldsets preserve the first legend's
exception. Import maps resolve only supplied resources, including scoped and
prefix mappings. matchMedia uses the preview viewport's Stylo device.

Canvas 2D supports paths, tangent arcs, curves, rounded rectangles, transforms, clipping,
solid/gradient paints, line styles, compositing, and ImageData read/write in the
engine. `drawImage` accepts canvas snapshots and supplied raster/SVG images,
including cropping, scaling, and image smoothing. Path2D supports retained paths,
valid SVG path strings, copying, transformed addition, and fill/stroke hit tests.
Its bitmap persists across preview frames and resets on width/height assignment.
Text supports fillText, strokeText, measureText, supplied fonts, alignment,
direction, baselines, maxWidth, fontKerning, letterSpacing, and wordSpacing.
Text paints currently require solid colors;
glyph rasterization is incomplete. Patterns, shadows, filters,
and canvas export remain unavailable. Canvas
has a 16-megapixel bitmap/readback limit, an 8192-pixel per-axis limit, and bounded
path/clip/state stacks. Unsupported method calls and exceeded limits produce
diagnostics; assigning unsupported drawing properties may have no visual effect.
This is not complete browser compatibility.

Collapsed selects render selected labels, follow live option/value changes and
form reset, and share intrinsic metrics with native rendering. Single-line
inputs retain font baselines, line-height minima, text alignment, and spaces.
Input types are case-insensitive with the standard text fallback; specialized
number/date/color controls remain partial. Select popups and listboxes are not
implemented. Progress and meter elements resolve numeric constraints and render
native tracks. Fieldsets reserve space for their first rendered legend and leave the
matching border gap. Native control antialiasing, indeterminate animation, custom
control pseudo-elements, and vertical fieldsets remain incomplete.

[conformance/README.md](../../conformance/README.md) lists the expected values the native and
WASM tests read.

# Changelog

Changes to Kition HTML, newest first. A version is the `version` in `kit.json`.

## Unreleased

## 0.2.2027010117

- MP4 export reports the first script failure, its page time and the affected picture. This
  includes invalid script files, unhandled Promise rejections, exhausted instruction budgets
  and timers left due at the step limit. The movie starts at time zero, with the page's first
  animation frame, and runs scripts only through the last picture.

## 0.2.2026123007

- Changes since 0.2.2026122913.

## 0.2.2026122913

- Changes since 0.2.2026122801.

## 0.2.2026122821

- Changes since 0.2.2026122801.

## 0.2.2026122801

- An agent moves a comment thread and deletes a comment or a thread (`comment.move`, `comment.delete`), as a person does. The delete of a thread that got a reply the agent has not read is refused.
- An agent gives no name of its own with a comment: what it writes carries its own author, beside the person's.
- A page may be text without any tag. One whose tags were deleted, or their typing undone, was saved and did not open again, and deleting the last tag was refused.
- A file of another name than `.html` or `.htm`, and text without any tag that holds control characters, are not opened as a page, and no edit, draft or save leaves such a page.
- A page counts as unsaved until its file holds what it shows and its comments are kept, also when another person takes back what they did. After a save that failed, a change the file did not have could count as saved. A page also counted as changed because its kept comments came into it.
- A comment on a long passage of the source is kept. One on more than 500 characters was lost.
- The preview shows a change an extension or a workspace script makes in the page.
- A movie of more than 48 MB an agent exports arrives. The export never ended.
- A font of the computer is found by every name it has, in Traditional as in Simplified Chinese.
- A page may have text before its first tag, as the file of a template does. It did not open, and typing there was refused.
- `kition-html render` and `preview` refuse a page saved as UTF-16 without a byte order mark, in the words of the editor. They drew it as garbled text.
- What you opened in a page stays open when a font of the kit arrives after it, also when a canvas of the page has text in a font of the page's own. The page started again from the beginning.
- A font a page brings later, by a script, is used for all text that names it, in place of the kit's or the computer's font of that name. Which one drew the text was not defined.
- A font file that is damaged or cut short takes no font out. Text in the kit's or the computer's font of that name went to the next font the page names.
- The name of a font in an SVG image may be written in any case, as in the rest of the page.
- The longest movie the export dialog says follows a font that arrives later, also while the dialog is open. A page that font made longer was refused after Export.
- A page with a form feed or another control character opens and is edited like any other. It did not open at all.
- A movie waits, for at most ten seconds, for the files the page asks for while it runs, those a script asks for later included, and says which ones were not there. It was made without them when the workspace was still reading them, and nothing said so.
- A page with many timers goes on. One whose timers fired more than 128 times in one step stopped for good. A timer that another one cancels in the same moment does not run any more.
- A page whose file another program emptied opens empty. Its old source came back.
- Replace All refuses a page that would become too large before it changes anything, instead of running out of memory.
- A page's text is set in the fonts installed on the computer when the page names them, in SVG images and on a canvas too. It was drawn in Inter. A page's own fonts still go first, and a character a named font lacks is drawn by the next one the page names, then as before. A movie is exported with the fonts of the text it shows only later, too.
- Letters and digits beside Chinese, Japanese or Korean text are drawn in Inter when the page names no font the kit has. They were empty boxes in a page that named neither Inter nor `sans-serif`, in `<code>` too. In a page without Chinese, bold and italic words of such text are bold and italic: the whole line looked like its first word.
- The export dialog says the longest and the fastest movie the page may have, and takes no longer or faster one: one kept from the last export becomes the longest, in the dialog and in the movie. A long page's export was refused only after Export was pressed. The refusal an agent gets names the longest duration that fits.
- The source panel takes a page as large as the kit does, 8 MiB. It cut pasted text at 1 MiB without a word.

## 0.2.2026122601

- The editor loads only the font a page's text needs: Droid Sans Fallback for Chinese and Japanese, Nanum Gothic for Korean. It loaded both (5.8 MB) for either.
- The fonts are not in the kit's packages, so an update of the kit does not download them again.
- The summary of a page says what is in it (`Spring fair: 42 lines of HTML`, or `empty`). It was the size the page is laid out in.

## 0.2.7

- KHP conformance level `agent-ready`: `html_inspect {path, preview: true}` draws through the kit's
  own `file.render`, at `scale` up to 2.
- `agent.objectModel` is true, as the headless kit serves the object model: `html_query` reads it.
- `file.render` draws a page to the end of its content instead of cutting it at its viewport's edge, at
  most 1920 x 2880 CSS pixels; for a longer page the answer's `page` gives the whole size.
- `file.render` takes `target: { path }`, a CSS selector, and draws that element with a margin,
  wherever on the page it is. `html.resource-unavailable` names the element that asks for the missing
  file in the same form (`target.path`).
- The preview and the exported MP4 show a page to the end of its content, not only its first
  640 x 480 pixels. A long page opens at its top and scrolls; the preview draws up to 200,000 CSS
  pixels of a page, an MP4 up to 1920 x 2880.
- Chinese, Japanese and Korean text draws instead of boxes: the editor loads a face for each once a
  page needs it, and the headless kit has both built in.
- CSS animations and transitions run in the preview and in the MP4.
- `requestAnimationFrame` gives its callback the time of the frame, and `performance.now()` and
  `performance.timeOrigin` exist, so an animation that counts time moves.

## 0.2.6

- A page's comments live in the document's comments part (`comments.json`): `kit.json` declares
  `.html` and `.htm` in `collaboration.comments.home`, so the editor stores the threads there with
  the KDM state, and a page opened without its KDM state keeps them.
- Comments keep the people they mention (`Comment.mentions`, `kdm.CommentMentions`): `comment.add`,
  `comment.reply` and `comment.edit` take `mentions`, and `comment.list` gives them back.
- One comment permission rule by the person's role (KitCommon CM-C12): the comment commands run
  with the session's comment role, so a commenter changes and deletes only their own comments.

## 0.2.5

- Changes since 0.2.4.

## 0.2.4

- Changes since 0.2.3.

## 0.2.3

- Comment navigation resolves the current anchor and cycles through open threads with a surviving location.
- The manifest declares KHP 202612. The document format is unchanged.

## 0.2.2

- The editor uses Kition SDK 0.2.2. Agents use the same commands and data types in the editor and in headless sessions.

## 0.2.0

- Version 0.2.0: Kition's vocabulary unification is an incompatible change, so every Kition
  package moves from 0.1.x to 0.2.0 together. Protocol and format versions stay 1.
- The editor saves a page a moment after each change.
- Comment threads at points of the rendered page: the comments panel, pins over the preview, and
  `comment.*` commands for agents; comments are kept with the page's history, never in the file.
- The host keeps each person's view of a page (the preview's camera).
- Replace HTML… confirms its lease before it writes; a command that writes and has no lease plan
  is refused while others edit the page.
- In Chinese, the diagnostics bar says what it found in Chinese.

## 0.1.0

- The first public version of Kition HTML.

# Changelog

Changes to Kition HTML, newest first. A version is the `version` in `kit.json`.

## Unreleased

- The editor saves a page a moment after each change.
- Comment threads at points of the rendered page: the comments panel, pins over the preview, and
  `comment.*` commands for agents; comments are kept with the page's history, never in the file.
- The host keeps each person's view of a page (the preview's camera).
- Replace HTML… confirms its lease before it writes; a command that writes and has no lease plan
  is refused while others edit the page.
- In Chinese, the diagnostics bar says what it found in Chinese.

## 0.1.0

- The first public version of Kition HTML.

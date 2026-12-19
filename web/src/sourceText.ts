// Textarea offsets are UTF-16 and count CRLF as one. The KDM state retains the file's line endings.
import { diffChars } from 'diff'

export const displayed = (raw: string) => raw.replace(/\r\n?/g, '\n')

/** The UTF-16 offset of a position the engine counts in Unicode scalar values (characters). */
export function utf16Offset(text: string, characters: number) {
  let at = 0
  for (let i = 0; i < characters && at < text.length; i++) at += text.codePointAt(at)! > 0xffff ? 2 : 1
  return at
}

export function fileOffset(raw: string, offset: number) {
  let at = 0
  for (let i = 0; i < offset && at < raw.length; i++, at++) {
    if (raw[at] === '\r' && raw[at + 1] === '\n') at++
  }
  return at
}

/** A browser input replaces a contiguous span. Retain the file bytes on either side. */
export function inputSource(raw: string, value: string) {
  if (!raw.includes('\r')) return value
  const old = displayed(raw)
  let start = 0, end = old.length, nextEnd = value.length
  while (start < end && start < nextEnd && old[start] === value[start]) start++
  while (end > start && nextEnd > start && old[end-1] === value[nextEnd-1]) { end--; nextEnd-- }
  const eol = raw.match(/\r\n|\r|\n/)?.[0] ?? '\n'
  return raw.slice(0, fileOffset(raw, start)) + value.slice(start, nextEnd).replace(/\n/g, eol) + raw.slice(fileOffset(raw, end))
}

/** Keep selection endpoints attached to surviving text across disjoint edits. A selected
 * passage that was deleted collapses at its former position. */
export function updateField(area: HTMLTextAreaElement, next: string) {
  const old = area.value
  if (old === next) return
  const changes = diffChars(old, next, { maxEditLength: 512 })
  function move(offset: number) {
    let before = 0, after = 0
    if (changes) {
      for (const piece of changes) {
        const n = piece.value.length
        if (piece.added) { after += n; continue }
        if (before + n > offset) return after + (piece.removed ? 0 : offset - before)
        before += n
        if (!piece.removed) after += n
      }
      return after
    }
    // A large replacement: keep positions in the unchanged prefix and suffix.
    while (before < old.length && before < next.length && old[before] === next[before]) before++
    if (offset <= before) return offset
    let end = old.length, newEnd = next.length
    while (end > before && newEnd > before && old[end - 1] === next[newEnd - 1]) { end--; newEnd-- }
    return offset < end ? before : newEnd + offset - end
  }
  const start = move(area.selectionStart), end = move(area.selectionEnd)
  const direction = area.selectionDirection, top = area.scrollTop, left = area.scrollLeft
  area.value = next
  area.setSelectionRange(start, end, direction)
  area.scrollTop = top
  area.scrollLeft = left
}

/** The field offset (UTF-16, CRLF as one) of character `chars` (Unicode scalar values) of the raw source. */
export function fieldOffset(raw: string, chars: number) {
  return displayed(raw.slice(0, utf16Offset(raw, chars))).length
}

/** The character offset (Unicode scalar values, as the engine counts) of field offset `offset` in the raw source. */
export function charOffset(raw: string, offset: number) {
  return [...raw.slice(0, fileOffset(raw, offset))].length
}

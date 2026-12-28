/**
 * Comments on the page's source (comments-by-hand-1216): a textarea cannot tint a range of its
 * text, so this draws over it, laid out by a mirror of the field (its font, wrap, padding and
 * scroll), following the field as it scrolls and as the text changes:
 * - each open thread on a range of the source (`{ ids: ["page"], field: "source", range }`), and a
 *   resolved one while the person has it selected in the panel (`useShownResolved`), as Tessera's
 *   range marker (`markerProps` with `rects`): a tint per line, the flag at its start;
 * - the range of a comment being written (H4, `pending`), dashed;
 * - the comment button beside the selected text (H3), and the thread beside its mark (H6), under
 *   the text it is about.
 * The tints let presses through to the field: a press on commented text puts the caret there.
 */
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type RefObject } from 'react'
import { CommentMarker, IconButton, TesseraIcons, useFrameComments, useKitEditor, type CommentAnchor } from '@kition/base/editor'
import { displayed, fieldOffset } from './sourceText'
import { CommentBeside, around, type Box } from './CommentBeside'
import { useShownResolved } from './CommentPins'

/** A range of the field's text, in field offsets (UTF-16, CRLF as one). */
export type FieldRange = { start: number; end: number }

/**
 * The rectangles of field offsets `[from, to)` relative to `area`'s box, one per line, laid out by
 * `mirror` (the field's copy) at the field's scroll; not clipped to its view.
 */
function layoutRects(area: HTMLTextAreaElement, mirror: HTMLElement, text: string, from: number, to: number): Box[] {
  const value = `${text}\u200b`
  if (mirror.textContent !== value) mirror.textContent = value
  mirror.scrollTop = area.scrollTop
  mirror.scrollLeft = area.scrollLeft
  const node = mirror.firstChild
  if (!node) return []
  const range = document.createRange()
  range.setStart(node, Math.min(from, text.length))
  range.setEnd(node, Math.min(to, text.length))
  const box = area.getBoundingClientRect()
  return Array.from(range.getClientRects()).filter((rect) => rect.width > 0).map((rect) => ({ x: rect.left - box.left, y: rect.top - box.top, width: rect.width, height: rect.height }))
}

/** The rectangles of field offsets `[from, to)` in `area`'s client area (the parts in its view). */
export function fieldRects(area: HTMLTextAreaElement, mirror: HTMLElement, text: string, from: number, to: number): Box[] {
  return layoutRects(area, mirror, text, from, to).flatMap((rect) => {
    const x = Math.max(0, rect.x)
    const y = Math.max(0, rect.y)
    const right = Math.min(area.clientWidth, rect.x + rect.width)
    const bottom = Math.min(area.clientHeight, rect.y + rect.height)
    return right > x && bottom > y ? [{ x, y, width: right - x, height: bottom - y }] : []
  })
}

/** The range of the source a thread is on, in field offsets of `raw`; null for another anchor or an empty range. */
export function sourceRange(anchor: CommentAnchor | undefined, raw: string): FieldRange | null {
  const range = anchor?.field === 'source' ? anchor.range : undefined
  if (!range || !(range.end > range.start)) return null
  return { start: fieldOffset(raw, range.start), end: fieldOffset(raw, range.end) }
}

/** Brings `[start, end)` of the field into its view: its first line a third of the way down. */
export function revealRange(area: HTMLTextAreaElement, mirror: HTMLElement, text: string, range: FieldRange) {
  const [first] = layoutRects(area, mirror, text, range.start, Math.max(range.end, range.start + 1))
  if (!first || (first.y >= 24 && first.y + first.height <= area.clientHeight - 24)) return
  area.scrollTop = Math.max(0, area.scrollTop + first.y - area.clientHeight / 3)
}

export function SourceComments({ field, source, pending, beside, onBeside, onNew, reveal, start }: {
  field: RefObject<HTMLTextAreaElement | null>
  /** The raw source the field shows (CRLF kept). */
  source: string
  /** The range of a comment being written, in field offsets. */
  pending: FieldRange | null
  /** The thread shown beside its mark, in the source or the preview. */
  beside: string | null
  onBeside: (thread: string | null) => void
  /** Starts a comment on the field's selection (the button beside it). */
  onNew: () => void
  /** Receives the function that brings a range into the field's view (`onActivate`). */
  reveal: { current: ((range: FieldRange) => void) | null }
  /** Receives New Comment, for the field's own key; null for a person who may not comment. */
  start: { current: (() => void) | null }
}) {
  const comments = useFrameComments()
  const shownResolved = useShownResolved(comments)
  start.current = comments?.canComment ? comments.startNew : null
  const { t } = useKitEditor()
  const mirror = useRef<HTMLDivElement>(null)
  const layer = useRef<HTMLDivElement>(null)
  // Redrawn as the field scrolls, resizes, and its selection or focus changes.
  const [, redraw] = useState(0)
  const [size, setSize] = useState({ width: 0, height: 0 })
  // While the mouse selects, the comment button waits: under the pointer it would end the drag.
  const pressing = useRef(false)
  useLayoutEffect(() => {
    const area = field.current
    if (!area) return
    const again = () => redraw((n) => n + 1)
    const press = () => { pressing.current = true }
    const release = () => {
      if (!pressing.current) return
      pressing.current = false
      again()
    }
    area.addEventListener('pointerdown', press)
    window.addEventListener('pointerup', release, true)
    window.addEventListener('pointercancel', release, true)
    const resized = () => setSize({ width: area.clientWidth, height: area.clientHeight })
    resized()
    const events = ['scroll', 'select', 'keyup', 'pointerup', 'focus', 'blur', 'input']
    for (const event of events) area.addEventListener(event, again)
    document.addEventListener('selectionchange', again)
    const observer = new ResizeObserver(() => {
      resized()
      again()
    })
    observer.observe(area)
    return () => {
      area.removeEventListener('pointerdown', press)
      window.removeEventListener('pointerup', release, true)
      window.removeEventListener('pointercancel', release, true)
      for (const event of events) area.removeEventListener(event, again)
      document.removeEventListener('selectionchange', again)
      observer.disconnect()
    }
  }, [field])
  const text = displayed(source)
  reveal.current = useCallback((range: FieldRange) => {
    const area = field.current
    if (area && mirror.current) revealRange(area, mirror.current, displayed(source), range)
  }, [field, source])
  // A comment field is open: the button beside the selection steps aside.
  const [writing, setWriting] = useState(false)
  useEffect(() => {
    const check = () => setWriting(document.querySelector('[data-testid$="-comments-panel-composer-input"]') !== null)
    check()
    const observer = new MutationObserver(check)
    observer.observe(document.body, { childList: true, subtree: true })
    return () => observer.disconnect()
  }, [])

  const area = field.current
  const shadow = mirror.current
  const rects = (range: FieldRange) => (area && shadow ? fieldRects(area, shadow, text, range.start, range.end) : [])
  const marks = comments && area && shadow ? comments.threads.flatMap((thread) => {
    if (thread.resolved && thread.id !== shownResolved) return []
    const range = sourceRange(thread.anchor as CommentAnchor, source)
    if (!range) return []
    const boxes = rects(range)
    return boxes.length ? [{ thread: thread.id, boxes }] : []
  }) : []
  const pendingBoxes = pending ? rects(pending) : []
  // The comment button: at the field's right edge, on the line where the selected text ends, while
  // the field has the keyboard (beside the text it would cover a co-editor's caret or the next words).
  let button: Box | null = null
  if (comments?.canComment && area && shadow && !writing && !pressing.current && document.activeElement === area && area.selectionEnd > area.selectionStart) {
    const last = rects({ start: area.selectionStart, end: area.selectionEnd }).at(-1)
    if (last) button = { x: size.width - 32, y: last.y + last.height / 2 - 12, width: 24, height: 24 }
  }
  // Closing the thread beside its mark ends its selection, unless the panel shows it.
  const closeBeside = () => {
    onBeside(null)
    if (comments && !comments.shown && comments.selected) comments.select(null)
  }
  const shown = beside ? marks.find((mark) => mark.thread === beside) : undefined
  const shownProps = shown && comments ? comments.markerProps(shown.thread) : null
  return (
    <>
      <div aria-hidden="true" ref={mirror} className="html-source-mirror html-comments-mirror" />
      <div ref={layer} className="html-source-comments" data-testid="html-source-comments">
        {pendingBoxes.length > 0 && (
          <div className="html-comment-pending-range">
            {pendingBoxes.map((box, index) => <span key={index} className="html-comment-pending" data-testid="html-comment-pending" style={{ left: box.x, top: box.y, width: box.width, height: box.height }} />)}
          </div>
        )}
        {comments && marks.map(({ thread, boxes }) => {
          const props = comments.markerProps(thread)
          if (!props) return null
          return (
            <span key={thread} className="html-source-mark" data-comment-thread={thread}>
              <CommentMarker {...props} renderThread={undefined} rects={boxes} onPress={(event) => {
                props.onPress?.(event)
                onBeside(beside === thread ? null : thread)
              }} />
            </span>
          )
        })}
        {button && (
          <span className="html-comment-selection" style={{ left: button.x, top: button.y }} onPointerDown={(event) => event.preventDefault()} onMouseDown={(event) => event.preventDefault()}>
            <IconButton icon={TesseraIcons.MessageSquarePlusIcon} label={t('commonNewComment')} size="xs" onClick={() => {
              onNew()
              comments?.startNew()
            }} data-testid="html-comment-selection" />
          </span>
        )}
        {shown && shownProps?.renderThread && (
          <CommentBeside thread={shown.thread} about={around(shown.boxes)!} bounds={size} onClose={closeBeside}>
            {shownProps.renderThread(closeBeside)}
          </CommentBeside>
        )}
      </div>
    </>
  )
}

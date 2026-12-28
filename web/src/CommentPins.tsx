/**
 * Comments on a page (KitCommon CM-C; the engine's `comment.*`): the frame's comments button and
 * panel come from `commentOptions`; this draws over the preview:
 * - the pins of the threads at a point of the rendered page (CSS pixels from its top-left corner),
 *   so a pin moves with the view; a resolved thread has none, unless the person selects it in the
 *   panel while it is resolved (H5; plan 5.2 D1): then its pin shows while it stays selected;
 * - the element a press chose (what a new comment goes on, H1), and the place of a comment being
 *   written (H4, `pending`), dashed;
 * - the thread beside its pin (H6), under the element at its point.
 * A point names no element that lasts (the page's elements have no identity from one source to the
 * next), so a pin stays at its point when the page changes.
 */
import { useEffect, useRef, useState } from 'react'
import { CommentMarker, useFrameComments, type CommentAnchor, type CommentsController } from '@kition/base/editor'
import type { ViewStore } from './CanvasScrollbars'
import { CommentBeside, type Box } from './CommentBeside'

/** A pin's size (Tessera's `CommentMarker`); pins on one spot step aside by this. */
const PIN = 24

/** An element of the page under a point, as the engine reads it (`elementAt`): CSS pixels. */
export type PageElement = { tag: string; text: string; x: number; y: number; width: number; height: number }
/** What a press on the page chose: the point, and the element there (null over the page itself). */
export type PagePlace = { point: { x: number; y: number }; element: PageElement | null }

/** Where a thread's anchor is on the page, in CSS pixels; null when it names no point of the page. */
export function pinSpot(anchor: Pick<CommentAnchor, 'page' | 'point'>): { x: number; y: number } | null {
  const point = anchor.point
  if ((anchor.page ?? 'page') !== 'page' || !point || !Number.isFinite(point.x) || !Number.isFinite(point.y)) return null
  return { x: point.x, y: point.y }
}

/**
 * The resolved thread whose mark shows: the one the person selected (in the panel) while it was
 * resolved, as long as it stays selected and resolved; null for none. Resolving the selected thread
 * hides its mark; selecting it again shows it.
 */
export function useShownResolved(comments: CommentsController | null): string | null {
  const selected = comments?.selected ?? null
  const resolved = selected !== null && comments?.threads.find((thread) => thread.id === selected)?.resolved === true
  const [shown, setShown] = useState<string | null>(null)
  const last = useRef(selected)
  useEffect(() => {
    if (last.current !== selected) {
      last.current = selected
      setShown(resolved ? selected : null)
    } else if (!resolved) setShown(null)
  }, [selected, resolved])
  return shown
}

/** The longest quote of an element's text a new thread carries; longer text is cut with an ellipsis. */
const QUOTE = 200

/** The anchor of a new thread on a place a press chose: its point, quoting the element there. */
export function placeAnchor(place: PagePlace, label: string): CommentAnchor {
  const text = place.element?.text ?? ''
  const quote = text.length > QUOTE ? `${text.slice(0, QUOTE - 1)}…` : text
  return { page: 'page', point: { x: Math.round(place.point.x), y: Math.round(place.point.y) }, ...(quote ? { quote } : {}), label: place.element ? `<${place.element.tag}>` : label }
}

/** The view, after each change the canvas reports. */
function useView(views: ViewStore) {
  const [view, setView] = useState(views.get)
  useEffect(() => {
    setView(views.get())
    const stop = views.subscribe(() => setView(views.get()))
    return () => { stop() }
  }, [views])
  return view
}

export function CommentPins({ views, chosen, pending, beside, onBeside, elementAt }: {
  views: ViewStore
  /** The place a press chose, outlined while it is what a new comment goes on. */
  chosen: PagePlace | null
  /** The place of a comment being written. */
  pending: PagePlace | null
  /** The thread shown beside its mark, in the preview or the source. */
  beside: string | null
  onBeside: (thread: string | null) => void
  /** The element at a point of the page now, to place a thread beside it. */
  elementAt: (x: number, y: number) => Promise<PageElement | null>
}) {
  const comments = useFrameComments()
  const view = useView(views)
  const shownResolved = useShownResolved(comments)
  // The element under the point of the thread shown beside its pin, read when it opens.
  const [aboutBox, setAboutBox] = useState<{ thread: string; box: PageElement | null } | null>(null)
  const besideThread = beside ? comments?.threads.find((thread) => thread.id === beside) : undefined
  const besideSpot = besideThread ? pinSpot(besideThread.anchor as CommentAnchor) : null
  useEffect(() => {
    if (!beside || !besideSpot) return
    let current = true
    void elementAt(besideSpot.x, besideSpot.y).then((box) => { if (current) setAboutBox({ thread: beside, box }) }, () => undefined)
    return () => { current = false }
  }, [beside, besideSpot?.x, besideSpot?.y, elementAt])
  if (!view || !(view.zoom > 0)) return null
  const onScreen = (box: Box): Box => ({ x: (box.x - view.x) * view.zoom, y: (box.y - view.y) * view.zoom, width: box.width * view.zoom, height: box.height * view.zoom })
  const taken = new Map<string, number>()
  const pins = comments ? comments.threads.flatMap((thread) => {
    if (thread.resolved && thread.id !== shownResolved) return []
    const spot = pinSpot(thread.anchor as CommentAnchor)
    if (!spot) return []
    const x = (spot.x - view.x) * view.zoom
    const y = (spot.y - view.y) * view.zoom
    if (x < -PIN || y < 0 || x > view.width || y > view.height + PIN) return []
    const key = `${Math.round(x)},${Math.round(y)}`
    const stack = taken.get(key) ?? 0
    taken.set(key, stack + 1)
    return [{ thread: thread.id, x: x + stack * (PIN + 2), y }]
  }) : []
  const outline = (place: PagePlace) => place.element
    ? onScreen(place.element)
    : { x: (place.point.x - view.x) * view.zoom - 6, y: (place.point.y - view.y) * view.zoom - 6, width: 12, height: 12 }
  // Closing the thread beside its mark ends its selection, unless the panel shows it.
  const closeBeside = () => {
    onBeside(null)
    if (comments && !comments.shown && comments.selected) comments.select(null)
  }
  const shown = beside ? pins.find((pin) => pin.thread === beside) : undefined
  const shownProps = shown && comments ? comments.markerProps(shown.thread) : null
  // Beside the element at the pin's point when it is known, else under the pin.
  const about = shown
    ? aboutBox?.thread === shown.thread && aboutBox.box ? onScreen(aboutBox.box) : { x: shown.x, y: shown.y - PIN, width: PIN, height: PIN }
    : null
  if (!pins.length && !chosen && !pending) return null
  return (
    <div className="html-comment-pins" data-testid="html-comment-pins">
      {chosen && !pending && <span className="html-comment-chosen" data-testid="html-comment-chosen" style={box(outline(chosen))} />}
      {pending && <span className="html-comment-pending html-comment-pending-place" data-testid="html-comment-pending" style={box(outline(pending))} />}
      {comments && pins.map(({ thread, x, y }) => {
        const props = comments.markerProps(thread)
        return props ? (
          <span key={thread} className="html-comment-pin" data-thread={thread} data-comment-thread={thread} style={{ left: x, top: y }} onPointerDown={(event) => event.stopPropagation()} onDoubleClick={(event) => event.stopPropagation()}>
            <CommentMarker {...props} renderThread={undefined} onPress={(event) => {
              props.onPress?.(event)
              onBeside(beside === thread ? null : thread)
            }} />
          </span>
        ) : null
      })}
      {shown && about && shownProps?.renderThread && (
        <CommentBeside thread={shown.thread} about={about} bounds={{ width: view.width, height: view.height }} onClose={closeBeside}>
          {shownProps.renderThread(closeBeside)}
        </CommentBeside>
      )}
    </div>
  )
}

const box = (rect: Box) => ({ left: rect.x, top: rect.y, width: rect.width, height: rect.height })

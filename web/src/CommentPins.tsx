/**
 * Comments on a page (KitCommon CM-C; the engine's `comment.*`): the frame's comments button and
 * panel come from `commentOptions`; this draws the pins over the preview. A thread sits at a point
 * of the rendered page (CSS pixels from its top-left corner), so its pin moves with the view.
 */
import { useEffect, useState } from 'react'
import { CommentMarker, useFrameComments, type CommentAnchor, type KitCanvasView } from '@kition/sdk/editor'
import type { ViewStore } from './CanvasScrollbars'

/** A pin's size (Tessera's `CommentMarker`); pins on one spot step aside by this. */
const PIN = 24

/** Where a thread's anchor is on the page, in CSS pixels; null when it names no point of the page. */
export function pinSpot(anchor: Pick<CommentAnchor, 'page' | 'point'>): { x: number; y: number } | null {
  const point = anchor.point
  if ((anchor.page ?? 'page') !== 'page' || !point || !Number.isFinite(point.x) || !Number.isFinite(point.y)) return null
  return { x: point.x, y: point.y }
}

/** The anchor of a new thread: the middle of the preview's view, kept on the page. */
export function viewAnchor(view: KitCanvasView | null, width: number, height: number, label: string): CommentAnchor | null {
  if (!view || !(view.zoom > 0) || !(width > 0) || !(height > 0)) return null
  const x = Math.round(Math.min(Math.max(view.x + view.width / view.zoom / 2, 0), width))
  const y = Math.round(Math.min(Math.max(view.y + view.height / view.zoom / 2, 0), height))
  return { page: 'page', point: { x, y }, label }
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

/** The open threads' pins over the preview (inside the canvas). A press opens the thread in the comments panel. */
export function CommentPins({ views }: { views: ViewStore }) {
  const comments = useFrameComments()
  const view = useView(views)
  if (!comments || !view || !comments.threads.length) return null
  const taken = new Map<string, number>()
  const pins = comments.threads.flatMap((thread) => {
    if (thread.resolved) return []
    const spot = pinSpot(thread.anchor as CommentAnchor)
    if (!spot) return []
    const x = (spot.x - view.x) * view.zoom
    const y = (spot.y - view.y) * view.zoom
    if (x < -PIN || y < 0 || x > view.width || y > view.height + PIN) return []
    const key = `${Math.round(x)},${Math.round(y)}`
    const stack = taken.get(key) ?? 0
    taken.set(key, stack + 1)
    return [{ thread: thread.id, x: x + stack * (PIN + 2), y }]
  })
  if (!pins.length) return null
  return (
    <div className="html-comment-pins" data-testid="html-comment-pins">
      {pins.map(({ thread, x, y }) => {
        const props = comments.markerProps(thread)
        return props ? (
          <span key={thread} className="html-comment-pin" data-thread={thread} style={{ left: x, top: y }} onPointerDown={(event) => event.stopPropagation()} onDoubleClick={(event) => event.stopPropagation()}>
            <CommentMarker {...props} />
          </span>
        ) : null
      })}
    </div>
  )
}

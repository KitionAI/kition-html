/**
 * A comment thread shown beside its mark (H6, `markers: 'kit'`): the frame's thread
 * (`markerProps(id).renderThread`) in a card the kit places itself, under what the thread is about
 * (above it when there is no room below), so it never covers the text or the element it is on.
 * Escape and a press outside it close it.
 */
import { useEffect, useRef, type ReactNode } from 'react'

export type Box = { x: number; y: number; width: number; height: number }

/** The smallest box holding all of `boxes`; null for none. */
export function around(boxes: readonly Box[]): Box | null {
  if (!boxes.length) return null
  const x0 = Math.min(...boxes.map((box) => box.x))
  const y0 = Math.min(...boxes.map((box) => box.y))
  const x1 = Math.max(...boxes.map((box) => box.x + box.width))
  const y1 = Math.max(...boxes.map((box) => box.y + box.height))
  return { x: x0, y: y0, width: x1 - x0, height: y1 - y0 }
}

/** The card's width, and the room it wants below what it is about before it goes above it. */
const WIDTH = 320
const ROOM = 200
const GAP = 8

export function CommentBeside({ thread, about, bounds, onClose, children }: {
  thread: string
  /** What the thread is about, in the overlay's pixels. */
  about: Box
  /** The overlay's size. */
  bounds: { width: number; height: number }
  onClose: () => void
  children: ReactNode
}) {
  const card = useRef<HTMLDivElement>(null)
  const close = useRef(onClose)
  close.current = onClose
  useEffect(() => {
    const key = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && !event.defaultPrevented) close.current()
    }
    // A press outside the card closes it; a press on the thread's own mark toggles it there.
    const press = (event: PointerEvent) => {
      const target = event.target instanceof Element ? event.target : null
      if (!target || card.current?.contains(target) || target.closest(`[data-comment-thread="${thread}"]`)) return
      // Menus and dialogs the thread opens (its more menu) are drawn outside the card.
      if (target.closest('[role="menu"], [role="dialog"], .kui-popover-panel')) return
      close.current()
    }
    window.addEventListener('keydown', key)
    window.addEventListener('pointerdown', press, true)
    return () => {
      window.removeEventListener('keydown', key)
      window.removeEventListener('pointerdown', press, true)
    }
  }, [thread])
  const width = Math.max(160, Math.min(WIDTH, bounds.width - 2 * GAP))
  const left = Math.min(Math.max(GAP, about.x), Math.max(GAP, bounds.width - width - GAP))
  const below = about.y + about.height + GAP
  const fitsBelow = bounds.height - below >= ROOM || bounds.height - below >= about.y - GAP
  const place = fitsBelow
    ? { top: below, maxHeight: Math.max(120, bounds.height - below - GAP) }
    : { bottom: bounds.height - about.y + GAP, maxHeight: Math.max(120, about.y - 2 * GAP) }
  return (
    <div ref={card} className="kui-popover-panel kui-comment-popover html-comment-beside" data-testid="html-comment-beside" data-thread={thread}
      style={{ left, width, ...place }} onPointerDown={(event) => event.stopPropagation()} onDoubleClick={(event) => event.stopPropagation()}>
      {children}
    </div>
  )
}

/**
 * New Comment with nothing chosen (comments-by-hand-1216, H2; plan 5.2 D1, D5), and the keyboard
 * after a new comment's field closes (H10).
 *
 * - With nothing chosen, New Comment opens its field at once and asks for a place: the field says
 *   "Click to place a comment", its Send is disabled (and Mod+Enter sends nothing), a hint over the
 *   preview says what to do and the pointer there is a crosshair. A press on the page, or text
 *   selected in the source, is the place; then Send works. Escape cancels it, and the new comment
 *   with it. A thread never goes to a place the person did not point at (the middle of the view).
 * - When a new comment's field closes (sent, or Escape), the keyboard goes back to where the person
 *   was before (the source, or the editor over the preview), unless they put it somewhere else.
 */
import { useEffect, useRef, useSyncExternalStore, type RefObject } from 'react'
import { useFrameComments, useKitEditor } from '@kition/base/editor'

/** A request for a place: answered `true` when the person chose one, `false` when it ended without. */
export type PlaceRequests = ReturnType<typeof createPlaceRequests>

export function createPlaceRequests() {
  let waiting: ((chosen: boolean) => void) | null = null
  const listeners = new Set<() => void>()
  const settle = (chosen: boolean) => {
    const done = waiting
    if (!done) return
    waiting = null
    done(chosen)
    for (const listener of listeners) listener()
  }
  return {
    /** Whether a place is asked for now. */
    asking: () => waiting !== null,
    /** Asks for a place; a request still open is ended without one. */
    ask: () => {
      settle(false)
      const answer = new Promise<boolean>((resolve) => { waiting = resolve })
      for (const listener of listeners) listener()
      return answer
    },
    /** The person chose a place (the kit has it as what a new comment goes on). */
    chosen: () => settle(true),
    /** The request ends without a place. */
    cancel: () => settle(false),
    subscribe: (listener: () => void) => {
      listeners.add(listener)
      return () => void listeners.delete(listener)
    },
  }
}

const SEND = '[data-testid$="-comments-panel-new-thread"] [data-testid$="-comments-panel-composer-send"]'
const INPUT = '[data-testid$="-comments-panel-new-thread"] [data-testid$="-comments-panel-composer-input"]'

/**
 * The hint over the preview while a place is asked for, and the new comment's field held until one
 * is chosen. Rendered inside the editor frame (it reads the frame's comments).
 */
export function CommentPlacePrompt({ places }: { places: PlaceRequests }) {
  const comments = useFrameComments()
  const { t } = useKitEditor()
  const asking = useSyncExternalStore(places.subscribe, places.asking)
  const cancelNew = comments?.panelProps.onCancelNew
  const writing = (comments?.panelProps.newThread ?? null) !== null
  // The field closed (Escape, its Cancel) while a place was asked for: the request ends.
  const seenWriting = useRef(false)
  useEffect(() => {
    if (!asking) {
      seenWriting.current = false
      return
    }
    if (writing) seenWriting.current = true
    else if (seenWriting.current) places.cancel()
  }, [asking, writing, places])

  // Read when needed, so that the frame drawing again does not end and restart the hold below.
  const cancel = useRef(cancelNew)
  cancel.current = cancelNew
  const placeholder = useRef('')
  placeholder.current = t('commentPlaceField')
  useEffect(() => {
    if (!asking) return undefined
    const doc = document
    // Send stays disabled until a place is chosen; the field says why.
    let held: { send: HTMLButtonElement; input: HTMLTextAreaElement; placeholder: string } | null = null
    const hold = () => {
      const send = doc.querySelector<HTMLButtonElement>(SEND)
      const input = doc.querySelector<HTMLTextAreaElement>(INPUT)
      if (!send || !input) return
      if (!held || held.send !== send || held.input !== input) held = { send, input, placeholder: input.placeholder }
      if (!send.disabled) send.disabled = true
      if (input.placeholder !== placeholder.current) input.placeholder = placeholder.current
    }
    hold()
    const observer = new MutationObserver(hold)
    observer.observe(doc.body, { childList: true, subtree: true, attributes: true, attributeFilter: ['disabled', 'placeholder'] })
    // Mod+Enter in the field sends nothing while no place is chosen.
    const keys = (event: KeyboardEvent) => {
      if (event.key !== 'Enter' || !(event.metaKey || event.ctrlKey)) return
      if (!(event.target instanceof Element) || !event.target.matches(INPUT)) return
      event.preventDefault()
      event.stopPropagation()
    }
    // Escape that nothing else took (the field takes its own) cancels the request and the comment.
    const escape = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || event.defaultPrevented) return
      places.cancel()
      cancel.current?.()
    }
    window.addEventListener('keydown', keys, true)
    window.addEventListener('keydown', escape)
    return () => {
      observer.disconnect()
      window.removeEventListener('keydown', keys, true)
      window.removeEventListener('keydown', escape)
      // The field as the frame draws it again: its Send as its text allows, its own placeholder.
      if (held?.input.isConnected) {
        held.input.placeholder = held.placeholder
        held.send.disabled = !held.input.value.trim()
        // The place was chosen in the source or on the page: the keyboard goes back to the field.
        held.input.focus({ preventScroll: true })
      }
    }
  }, [asking, places])

  if (!asking) return null
  return (
    <div className="html-comment-place" data-testid="html-comment-place" role="status">
      <span className="html-comment-place-hint">{t('commentPlace')}</span>
    </div>
  )
}

/**
 * H10: when a new comment's field closes (sent, or Escape), the keyboard goes back to where the
 * person was: the source field, or the editor (its keyboard home) over the preview. Not when they
 * put it somewhere else meanwhile.
 */
export function useKeyboardBack(field: RefObject<HTMLTextAreaElement | null>) {
  const comments = useFrameComments()
  const writing = (comments?.panelProps.newThread ?? null) !== null
  // Where the keyboard was last in the document: the source, or the preview.
  const last = useRef<'source' | 'preview'>('source')
  useEffect(() => {
    const focused = (event: FocusEvent) => {
      const target = event.target instanceof Element ? event.target : null
      if (!target) return
      if (target === field.current) last.current = 'source'
      else if (target.closest('.html-preview-panel')) last.current = 'preview'
    }
    const pressed = (event: PointerEvent) => {
      const target = event.target instanceof Element ? event.target : null
      if (target?.closest('.html-preview-panel') && !target.closest('[data-testid$="-popover"], .html-comment-beside')) last.current = 'preview'
    }
    document.addEventListener('focusin', focused)
    document.addEventListener('pointerdown', pressed, true)
    return () => {
      document.removeEventListener('focusin', focused)
      document.removeEventListener('pointerdown', pressed, true)
    }
  }, [field])
  const was = useRef(writing)
  useEffect(() => {
    const closed = was.current && !writing
    was.current = writing
    if (!closed) return undefined
    const home = () => {
      const now = document.activeElement
      const app = document.querySelector<HTMLElement>('.kui-app')
      const nowhere = !now || now === document.body || now === app || now.closest('[data-testid$="-comments-panel"]') !== null
      if (!nowhere) return
      if (last.current === 'source' && field.current) field.current.focus({ preventScroll: true })
      else if (now !== app) app?.focus({ preventScroll: true })
    }
    home()
    // The panel settles over the next frames (the new thread listed and selected).
    const timers = [80, 250, 500].map((ms) => window.setTimeout(home, ms))
    return () => timers.forEach((timer) => window.clearTimeout(timer))
  }, [writing, field])
}

/** Draws nothing: the keyboard back after a new comment's field closes (H10), inside the frame. */
export function CommentKeyboard({ field }: { field: RefObject<HTMLTextAreaElement | null> }) {
  useKeyboardBack(field)
  return null
}

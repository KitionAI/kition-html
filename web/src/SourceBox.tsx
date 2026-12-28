import { useLayoutEffect, useRef, type ReactNode, type RefObject } from 'react'
import { useFrameFind } from '@kition/base/editor'

/** A match's UTF-16 offsets in the source it was found in (App converts the engine's characters). */
export type SourceMatch = { start: number; end: number; source: string }

export function SourceBox({ field, source, found, children }: {
  field: RefObject<HTMLTextAreaElement | null>
  source: string
  found: SourceMatch | null
  children: ReactNode
}) {
  const find = useFrameFind()
  const mirror = useRef<HTMLDivElement>(null)
  const mark = useRef<HTMLElement>(null)
  const match = found?.source === source ? found : null

  function syncScroll() {
    if (field.current && mirror.current) {
      mirror.current.scrollTop = field.current.scrollTop
      mirror.current.scrollLeft = field.current.scrollLeft
    }
  }

  useLayoutEffect(() => {
    const area = field.current
    if (!area || !match || !mark.current) return
    // A textarea counts a CRLF as one character. The mirror lays out the original text.
    const offset = (at: number) => source.slice(0, at).replace(/\r\n/g, '\n').length
    area.setSelectionRange(offset(match.start), offset(match.end))
    syncScroll()
    const bounds = area.getBoundingClientRect()
    const hit = mark.current.getBoundingClientRect()
    if (hit.top < bounds.top || hit.bottom > bounds.bottom) {
      area.scrollTop += hit.top - bounds.top - area.clientHeight / 3
      syncScroll()
    }
  }, [field, source, match])

  return (
    <div className="html-source-box" onScrollCapture={syncScroll}>
      {/* With the bar closed, Find Next scrolls to the native selection using the mirror's geometry. */}
      {match && <div className="html-source-mirror" ref={mirror} aria-hidden="true" style={{ visibility: find?.open ? 'visible' : 'hidden' }}>
        {source.slice(0, match.start)}<mark ref={mark}>{source.slice(match.start, match.end)}</mark>{source.slice(match.end)}
      </div>}
      {children}
    </div>
  )
}

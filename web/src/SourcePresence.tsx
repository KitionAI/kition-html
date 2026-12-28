import { useCallback, useLayoutEffect, useRef, useState, type RefObject } from 'react'
import { CollaborationOverlay, useKitEditor, usePresence, type CollaborationLocate, type KitPresence, type KitPresenceCaret } from '@kition/base/editor'
import { displayed, fileOffset } from './sourceText'

/** The mirror uses the textarea's wrap, padding, font and scroll. Only its geometry is used. */
export function SourcePresence({ field, source }: { field: RefObject<HTMLTextAreaElement | null>; source: string }) {
  const mirror = useRef<HTMLDivElement>(null)
  const { host } = useKitEditor()
  const [local, setLocal] = useState<KitPresence | null>(null)
  usePresence(host, local)
  useLayoutEffect(() => {
    const area = field.current
    if (!area) return
    const update = () => {
      if (document.activeElement !== area) return
      const position = (offset: number) => ({ object: 'page', field: 'source', offset: [...source.slice(0, fileOffset(source, offset))].length })
      const a = position(area.selectionStart), b = position(area.selectionEnd)
      const backward = area.selectionDirection === 'backward'
      const textRange = { anchor: backward ? b : a, focus: backward ? a : b }
      setLocal({ selection: ['page'], caret: textRange.focus, textRange })
    }
    update()
    const events = ['focus', 'select', 'selectionchange', 'keyup', 'pointerup', 'input']
    for (const event of events) area.addEventListener(event, update)
    document.addEventListener('selectionchange', update)
    return () => {
      document.removeEventListener('selectionchange', update)
      for (const event of events) area.removeEventListener(event, update)
    }
  }, [field, source])
  const locate = useCallback<CollaborationLocate>(target => {
    const area = field.current, layer = mirror.current
    if (!area || !layer) return null
    const box = area.getBoundingClientRect()
    if (typeof target === 'string') {
      return target === 'page' || target === '*' ? { x: 2, y: 2, width: area.clientWidth-4, height: area.clientHeight-4 } : null
    }
    const offset = (position: KitPresenceCaret) => {
      if (position.object !== 'page' || position.field !== 'source' || !Number.isSafeInteger(position.offset) || position.offset < 0) return null
      let at = 0, count = 0
      for (const char of source) {
        if (count === position.offset) break
        at += char.length
        count++
      }
      return count === position.offset ? displayed(source.slice(0, at)).length : null
    }
    const a = offset('anchor' in target ? target.anchor : target)
    const b = offset('focus' in target ? target.focus : target)
    if (a === null || b === null) return null
    const value = displayed(source) + '\u200b'
    if (layer.textContent !== value) layer.textContent = value
    layer.scrollTop = area.scrollTop
    layer.scrollLeft = area.scrollLeft
    const node = layer.firstChild!
    const range = document.createRange()
    range.setStart(node, Math.min(a,b))
    range.setEnd(node, Math.max(a,b))
    if (range.collapsed && !range.getBoundingClientRect().height) range.setEnd(node, a+1)
    return Array.from(range.getClientRects()).flatMap(rect => {
      const x = Math.max(0, rect.left-box.left), y = Math.max(0, rect.top-box.top)
      const right = Math.min(area.clientWidth, rect.right-box.left + (a === b ? 1 : 0))
      const bottom = Math.min(area.clientHeight, rect.bottom-box.top)
      return right > x && bottom > y ? [{ x, y, width: a === b ? 1 : right-x, height: bottom-y }] : []
    })
  }, [field, source])
  return <><div aria-hidden="true" ref={mirror} className="html-source-mirror html-presence-mirror" /><CollaborationOverlay locate={locate} /></>
}

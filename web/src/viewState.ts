/**
 * The person's view of the page (Kit UI protocol section 7n, capability `view-state`; H5): the page
 * (`page`, the one page of an HTML document) and the preview's camera (`x`, `y`: the view's
 * top-left corner in CSS pixels; `zoom`), kept by the host per person and device, never in the file.
 * Read once when the page opens, after the preview has its first view (the camera is kept to the
 * page: the middle of the view moved onto it); written a second after the view stops changing,
 * when the page goes away and after each save (`useKitSession`'s `viewState`). A read-only
 * person's view is kept too; a write the host refuses changes nothing else.
 */
import { useCallback, useEffect, useRef, type RefObject } from 'react'
import { readViewState, writeViewState, type HostConnection, type KitCanvasHandle, type KitViewState } from '@kition/base/editor'

export type Camera = { x: number; y: number; zoom: number }
export type HtmlViewState = { v: 1; page?: string; camera?: Camera }

/** The page's id: an HTML document has one. */
const PAGE = 'page'
/** How long the view rests before it is written, ms. */
export const VIEW_STATE_PAUSE_MS = 1000

const finite = (value: unknown): value is number => typeof value === 'number' && Number.isFinite(value)

/** A kept view state, or null for anything else (another version, a malformed one). */
export function parseViewState(state: unknown): HtmlViewState | null {
  const value = state as { v?: unknown; page?: unknown; camera?: { x?: unknown; y?: unknown; zoom?: unknown } } | null
  if (!value || typeof value !== 'object' || value.v !== 1) return null
  const out: HtmlViewState = { v: 1 }
  if (typeof value.page === 'string' && value.page) out.page = value.page
  const camera = value.camera
  if (camera && finite(camera.x) && finite(camera.y) && finite(camera.zoom) && camera.zoom > 0) out.camera = { x: camera.x, y: camera.y, zoom: camera.zoom }
  return out
}

/** `camera` kept to the page (`width` × `height` CSS pixels): the middle of a view of `size` moved onto it. */
export function clampCamera(camera: Camera, size: { width: number; height: number }, width: number, height: number): Camera {
  if (!(size.width > 0) || !(size.height > 0) || !(width > 0) || !(height > 0)) return camera
  const half = { x: size.width / camera.zoom / 2, y: size.height / camera.zoom / 2 }
  const middle = { x: Math.min(width, Math.max(0, camera.x + half.x)), y: Math.min(height, Math.max(0, camera.y + half.y)) }
  return { x: middle.x - half.x, y: middle.y - half.y, zoom: camera.zoom }
}

/** Reads the kept view as the page opens and keeps the person's view as it changes. */
export function useHtmlViewState(host: HostConnection, doc: unknown, canvas: RefObject<KitCanvasHandle | null>, page: { width: number; height: number }, laidOut: boolean) {
  const path = host.init.document.path
  // A host that keeps no view state (no capability `view-state`) has nothing to read or write.
  const keeps = host.files.viewState !== undefined
  const restored = useRef<unknown>(null)
  const ready = useRef(false)
  const size = useRef(page)
  size.current = page
  // Read once per opened document, after the preview has its first view.
  useEffect(() => {
    if (!keeps || !doc || !laidOut || restored.current === doc) return
    ready.current = false
    let current = true
    void (async () => {
      const kept = parseViewState((await readViewState(host.files, path).catch(() => null))?.state ?? null)
      if (!current) return
      const view = canvas.current?.view()
      if (kept?.camera && (kept.page ?? PAGE) === PAGE && view) {
        canvas.current?.zoomTo(kept.camera.zoom)
        const zoom = canvas.current?.view()?.zoom ?? kept.camera.zoom
        const camera = clampCamera({ ...kept.camera, zoom }, view, size.current.width, size.current.height)
        canvas.current?.panTo(camera.x, camera.y)
      }
      // A cancelled read must not mark this document as restored.
      restored.current = doc
      ready.current = true
    })()
    return () => {
      current = false
    }
  }, [canvas, doc, host, keeps, laidOut, path])

  /** The view as kept now; undefined until the kept one was read. */
  const current = useCallback((): KitViewState | undefined => {
    if (!keeps || !ready.current) return undefined
    const view = canvas.current?.view()
    if (!view) return undefined
    const state: HtmlViewState = { v: 1, page: PAGE, camera: { x: view.x, y: view.y, zoom: view.zoom } }
    return { state }
  }, [canvas, keeps])

  const written = useRef<string | null>(null)
  const write = useCallback(() => {
    const value = current()
    if (!value) return
    const text = JSON.stringify(value.state)
    if (text === written.current) return
    written.current = text
    void writeViewState(host.files, path, value).catch(() => undefined)
  }, [current, host, path])

  const timer = useRef<number | null>(null)
  const moved = useCallback(() => {
    if (!keeps || !ready.current) return
    if (timer.current !== null) window.clearTimeout(timer.current)
    timer.current = window.setTimeout(() => {
      timer.current = null
      write()
    }, VIEW_STATE_PAUSE_MS)
  }, [keeps, write])

  // The page going away (closed, reloaded, hidden): written at once.
  useEffect(() => {
    const away = () => {
      if (timer.current !== null) window.clearTimeout(timer.current)
      timer.current = null
      write()
    }
    const hidden = () => {
      if (document.visibilityState === 'hidden') away()
    }
    window.addEventListener('pagehide', away)
    document.addEventListener('visibilitychange', hidden)
    return () => {
      window.removeEventListener('pagehide', away)
      document.removeEventListener('visibilitychange', hidden)
      away()
    }
  }, [write])
  return { moved, current }
}

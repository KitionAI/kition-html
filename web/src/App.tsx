import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore, type ReactNode } from 'react'
import {
  ContextMenu, EditorFrame, KitDocumentCanvas, KitEditorProvider, KitElement, MenuItem, MenuSeparator,
  catalogTabs, createKitStrings, fileTab, kitLeases, useFrameComments, useKitEditor, useKitEditorState, useKitSession, useUi, withObjectLease, withPhrases,
  type CommentAnchor, type CommentsOptions, type FindOptionsOfKit, type HostConnection, type KitCanvasHandle, type KitEngineInfo, type KitTool, type KitViewState, type RasterView,
} from '@kition/base/editor'
import manifest from '../../kit.json'
import { engineManifest } from './engine'
import { SourceBox, type SourceMatch } from './SourceBox'
import { charOffset, displayed, fileOffset, inputSource, updateField, utf16Offset } from './sourceText'
import { PageReplacement } from './PageReplacement'
import { SourcePresence } from './SourcePresence'
import { EDIT_TAB, htmlMenus } from './menus'
import { CanvasScrollbars, createViewStore, pageScrollArea } from './CanvasScrollbars'
import { planLease } from './leases'
import { CommentPins, pinSpot, placeAnchor, type PageElement, type PagePlace } from './CommentPins'
import { CommentKeyboard, CommentPlacePrompt, createPlaceRequests } from './CommentPlace'
import { SourceComments, sourceRange, type FieldRange } from './SourceComments'
import { useHtmlViewState } from './viewState'
import { loadMovieFiles, loadPageFiles } from './pageFiles'
import { movieFields } from './movieFields'

type HtmlState = { source: string }
const describe = (info: KitEngineInfo): HtmlState => ({ source: String(info.inspected.source ?? '') })
const catalogs = {
  'en-US': {
    source: 'HTML source', preview: 'Preview', limits: 'HTML, CSS and JavaScript preview', previewFailed: 'Could not update preview', verticalScroll: 'Vertical scroll', horizontalScroll: 'Horizontal scroll', sourceFailed: 'Could not update HTML',
    // A movie made while the page asks for files that are not there: which ones.
    movieWithout: 'The movie was made without files the page asks for',
    // Why a change was not made while others edit the page (leases.ts).
    leaseHeld: '{name} is editing this page', leaseHeldSomeone: 'Someone else is editing this page',
    leaseUnreachable: 'The other editors cannot be reached: the page cannot be replaced until the connection is back',
    leaseUnplanned: 'This change cannot be coordinated with the other editors, so it was not made',
    // A new comment thread's place: a place pressed on the page with no element there.
    commentPoint: 'A point on the page',
    // New Comment with nothing chosen: what its field says, and the hint over the preview.
    commentPlaceField: 'Click to place a comment',
    commentPlace: 'Click a place on the page, or select text in the source, to comment on it · Esc cancels',
    // A new comment thread on a range of the source: the line it starts on.
    commentLine: 'Line {line}',
    pasteFailed: 'Could not paste',
    // The export dialog's duration and frame rate, once the page's size allows less than the command.
    movieMost: '{label}, at most {most}',
  },
  'zh-CN': {
    source: 'HTML 源代码', preview: '预览', limits: 'HTML、CSS 和 JavaScript 预览', previewFailed: '无法更新预览', verticalScroll: '垂直滚动', horizontalScroll: '水平滚动', sourceFailed: '无法更新 HTML',
    movieWithout: '页面要加载的文件有缺失，导出的视频里没有它们',
    leaseHeld: '{name} 正在编辑这个页面', leaseHeldSomeone: '有人正在编辑这个页面',
    leaseUnreachable: '连不上其他编辑者：连接恢复前不能替换这个页面',
    leaseUnplanned: '这个修改无法和其他编辑者协调，所以没有执行',
    commentPoint: '页面上的一点',
    commentPlaceField: '点一下放置批注',
    commentPlace: '点击页面上的位置，或在源代码里选中文字，来批注 · Esc 取消',
    commentLine: '第 {line} 行',
    pasteFailed: '无法粘贴',
    movieMost: '{label}，最多 {most}',
  },
}
/**
 * The Chinese of the English names the frame draws through the editor's `phrase`: the menus'
 * labels (`menus.ts`), the engine's command titles (`commands()` in kition-html-kit), and the
 * unit of the byte count in Properties.
 */
const PHRASES = {
  'zh-CN': {
    Edit: '编辑', 'Replace HTML…': '替换 HTML…', 'Replace HTML': '替换 HTML', Undo: '撤销', Redo: '重做',
    'Click preview': '点击预览', 'Advance preview time': '推进预览时间', Inspect: '检查', 'Preview the page': '预览页面',
    'Export movie': '导出视频', Duration: '时长（毫秒）', Fps: '帧率', Bytes: '字节数',
  },
}

/**
 * A diagnostic as the bar shows it: its code, then what it says. In Chinese the sentence is the
 * kit's own (the engine writes English); a script's error text and a file's name stay as written.
 */
const ZH_DIAGNOSTICS: Record<string, (message: string) => string> = {
  'html.resource-unavailable': (message) => `页面要加载 ${/`[^`]*`/.exec(message)?.[0] ?? '一个文件'}，但无法加载，所以它没有显示。`,
  'html.javascript-error': (message) => `页面上的脚本出错：${message}`,
  'html.unsupported-filter': () => '有元素用了预览不绘制的 CSS 滤镜，所以它显示为未加滤镜。',
  'html.unsupported-backdrop-filter': () => '有元素用了预览不绘制的背景滤镜，所以它的背景显示为未加滤镜。',
}
const diagnosticText = (locale: string) => (item: { code: string; message: string }) =>
  `${item.code}: ${locale.startsWith('zh') ? ZH_DIAGNOSTICS[item.code]?.(item.message) ?? item.message : item.message}`

/** Whether each of the engine's commands writes, from its catalogue: read once per page. */
type Writes = { current: Map<string, boolean> }
const writesOf = (writes: Writes) => (command: string) => writes.current.get(command)

export function App({ host }: { host: HostConnection }) {
  const engine = useMemo(engineManifest, [])
  const writes = useRef(new Map<string, boolean>())
  // The person's view (page and camera) as the host keeps it after each save (viewState.ts).
  const keptView = useRef<(() => KitViewState | undefined) | null>(null)
  // An agent's step takes what its command's plan says (leases.ts); a step that writes and has no
  // plan takes the whole document, so it never runs unleased.
  const sessionOptions = useMemo(() => ({
    agentLeaseScope: (command: string, params: Record<string, unknown>) => {
      const plan = planLease(command, params, writesOf(writes))
      return plan ? plan.scope : '*'
    },
    viewState: () => keptView.current?.(),
  }), [])
  // The page opens with the KDM state the host stored for it (capability `kdm-state`) and the editor
  // writes it back on each save. A file changed outside Kition does not start the history over: the
  // engine writes what the file holds now on the stored KDM state as one `import` change
  // (`openWithKdmState`, UI-R1).
  const base = useKitSession(host, engine, describe, sessionOptions)
  useEffect(() => {
    if (!base.doc) return
    let current = true
    void base.doc.commands().then((list) => { if (current) writes.current = new Map(list.map((command) => [command.id, command.mutates])) })
    return () => { current = false }
  }, [base.doc])
  const t = useMemo(() => createKitStrings(catalogs, host.init.locale), [host])
  const pendingSource = useRef<Promise<unknown>>(Promise.resolve())
  // How many pictures a movie of the page may have, by its size (movie.rs): the export dialog
  // offers no longer or faster one.
  const [moviePictures, setMoviePictures] = useState(Infinity)
  // A command takes the lease its plan names while it runs; one that writes with no plan is refused
  // while a host coordinates leases (L4). Typing goes straight to the engine (`typeSource`): it merges as text.
  const run = useCallback<Session['run']>(async (command, params = {}, ...rest) => {
    if (command === 'file.export') {
      // The movie is of the page as it is typed, with the files it asks for.
      await pendingSource.current
      const { doc } = base
      if (!doc) return base.run(command, params, ...rest)
      const missing = await loadMovieFiles(doc, host, params).catch(() => [])
      try {
        // The movie is laid out with those files: when that makes it too long, the dialog says what fits.
        await doc.invoke<number>('moviePictures').then(setMoviePictures, () => undefined)
        const answer = await base.run(command, params, ...rest)
        if (answer !== null && missing.length) host.notify({ level: 'warning', title: t('movieWithout'), description: missing.join(', ') })
        return answer
      } finally {
        await doc.invoke('forgetMovieFiles').catch(() => undefined)
      }
    }
    const plan = planLease(command, params, writesOf(writes))
    if (!plan) {
      if (!kitLeases(host).available) return base.run(command, params, ...rest)
      host.notify({ level: 'warning', title: t('leaseUnplanned') })
      return null
    }
    if (!plan.scope) return base.run(command, params, ...rest)
    let answer: string | null = null
    await withObjectLease(host, plan.scope, async () => { answer = await base.run(command, params, ...rest) }, plan.permission ? { permission: plan.permission } : undefined)
    return answer
  }, [base.doc, base.run, host, t])
  const session = {
    ...base,
    run,
    save: async () => {
      await pendingSource.current
      return base.save()
    },
  }
  const phrase = useMemo(() => withPhrases((english) => english, PHRASES, host.init.locale), [host])
  const editor = useKitEditorState(session, host, t, 'html', phrase)
  return <KitEditorProvider editor={editor}><HtmlEditor session={session} typeSource={base.run} pendingSource={pendingSource} keptView={keptView} moviePictures={moviePictures} setMoviePictures={setMoviePictures} /></KitEditorProvider>
}

type Session = ReturnType<typeof useKitSession<HtmlState>>

/** How long the preview waits before it runs the page's clock on: while the page moves, and while it rests. */
const MOVING_MS = 30
const RESTING_MS = 100
/** The least time between two checks of a page that moves on its own. */
const CHECK_EVERY_MS = 500
/** How much of a long page the preview opens on, in CSS pixels: the viewport it is laid out in. */
const OPENING_HEIGHT = 480

type EditorProps = {
  session: Session
  typeSource: Session['run']
  pendingSource: { current: Promise<unknown> }
  keptView: { current: (() => KitViewState | undefined) | null }
  moviePictures: number
  setMoviePictures: (pictures: number) => void
}

function HtmlEditor({ session, typeSource, pendingSource, keptView, moviePictures, setMoviePictures }: EditorProps) {
  const editor = useKitEditor()
  const ui = useUi()
  const canvas = useRef<KitCanvasHandle | null>(null)
  const [zoom, setZoom] = useState(1)
  // The preview scrolls only a margin past the page, and has a scrollbar while the page is longer than the view.
  const views = useMemo(createViewStore, [])
  const pageWidth = session.doc?.width ?? 0
  const pageHeight = session.doc?.height ?? 0
  const panBounds = useMemo(() => pageScrollArea(pageWidth, pageHeight, zoom), [pageWidth, pageHeight, zoom])
  const previewPanel = useRef<HTMLElement>(null)
  // The person's view: read once the preview has its first view, written as it rests.
  // Pan bounds may report a view before the canvas fits the page. Its
  // memory is first populated by the fitted view in the resize observer.
  const viewMemory = useRef<RasterView | null>(null)
  const [laidOut, setLaidOut] = useState(false)
  // A long page opens at its top, as wide as the preview: fitted whole, its text could not be read.
  const initialArea = useMemo(() => (pageHeight > OPENING_HEIGHT ? { x0: 0, y0: 0, x1: pageWidth, y1: OPENING_HEIGHT } : null), [pageWidth, pageHeight])
  const pageSize = useMemo(() => ({ width: pageWidth, height: pageHeight }), [pageWidth, pageHeight])
  const kept = useHtmlViewState(editor.host, session.doc, canvas, pageSize, laidOut)
  keptView.current = kept.current
  const [source, setSource] = useState('')
  const [pending, setPending] = useState(0)
  const [, resized] = useState(0)
  const inFlight = useRef(0)
  const [diagnostics, setDiagnostics] = useState<string[]>([])
  const sourceField = useRef<HTMLTextAreaElement>(null)
  // File (KitCommon CM-S1: Properties…, from the engine's file.properties), then Edit.
  const { byId, host, t, phrase } = editor
  const tabs = useMemo(() => [fileTab({ byId, host, t }), ...catalogTabs(htmlMenus(t), { phrase })], [byId, host, t, phrase])
  const shown = useMemo(() => diagnosticText(editor.host.init.locale), [editor.host])
  const readOnly = editor.host.readOnly || ui.state('command:file.setSource', ['Edit']).denied

  const visible = useRef('')
  const composing = useRef(false)
  const dragging = useRef(false)
  const [settled, settle] = useState(0)
  // Keep the native field throughout preedit and selection drags. Once the gesture ends,
  // map both endpoints through any source edits that arrived in the meantime.
  useLayoutEffect(() => {
    if (inFlight.current || composing.current || dragging.current || !sourceField.current) return
    const raw = session.doc ? describe(session.doc.info).source : ''
    updateField(sourceField.current, displayed(raw))
    visible.current = raw
    setSource(raw)
  }, [session.doc, session.state?.source, session.change.revision, pending, settled])
  useEffect(() => {
    const release = () => {
      if (dragging.current) { dragging.current = false; settle(n => n+1) }
    }
    window.addEventListener('pointerup', release, true)
    window.addEventListener('pointercancel', release, true)
    window.addEventListener('blur', release)
    return () => {
      window.removeEventListener('pointerup', release, true)
      window.removeEventListener('pointercancel', release, true)
      window.removeEventListener('blur', release)
    }
  }, [])

  // Native textarea history loses its basis when an ordered update changes the value.
  // Both keyboard shortcuts and the browser's Edit menu use the document's personal history.
  const { runWhenEnabled } = editor
  useEffect(() => {
    const field = sourceField.current
    if (!field) return
    const history = (event: InputEvent) => {
      if (event.isComposing || composing.current) return
      if (event.inputType !== 'historyUndo' && event.inputType !== 'historyRedo') return
      event.preventDefault()
      if (!readOnly) void runWhenEnabled(event.inputType === 'historyUndo' ? 'edit.undo' : 'edit.redo')
    }
    field.addEventListener('beforeinput', history)
    return () => field.removeEventListener('beforeinput', history)
  }, [readOnly, runWhenEnabled])

  // Comments (KitCommon CM-C, comments-by-hand-1216): the frame's button and panel over the
  // engine's `comment.*`. A new thread goes on what the person pointed at last: the text selected
  // in the source (a range of it; with only a caret, the word there), or the place pressed on the
  // rendered page (its point, quoting the element there). With nothing chosen the field opens and
  // asks for a place (CommentPlace.tsx); Send waits for one, and Escape cancels (D1, D5).
  const chosen = useRef<Chosen>(null)
  const [chosenPlace, setChosenPlace] = useState<PagePlace | null>(null)
  const [commentPending, setCommentPending] = useState<{ range?: FieldRange; place?: PagePlace } | null>(null)
  const [beside, setBeside] = useState<string | null>(null)
  const revealSource = useRef<((range: FieldRange) => void) | null>(null)
  const startComment = useRef<(() => void) | null>(null)
  const places = useMemo(createPlaceRequests, [])
  const placing = useSyncExternalStore(places.subscribe, places.asking)
  const [menu, setMenu] = useState<ContextMenuAt | null>(null)
  const elementAt = useCallback(async (x: number, y: number) => {
    const found = session.doc ? await session.doc.invoke<string | null | undefined>('elementAt', x, y) : null
    return found ? JSON.parse(found) as PageElement : null
  }, [session.doc])
  /** A press (or a right-click) on the page chooses the place and the element there. */
  const choosePlace = useCallback((point: { x: number; y: number }) => {
    const place = elementAt(point.x, point.y).catch(() => null).then((element) => ({ point, element }))
    const choice: Chosen = { kind: 'place', place }
    chosen.current = choice
    setChosenPlace({ point, element: null })
    void place.then((known) => { if (chosen.current === choice) setChosenPlace(known) })
  }, [elementAt])
  /** The person selected text, or put the caret, in the source; selected text answers a request for a place. */
  const chooseSource = useCallback(() => {
    chosen.current = { kind: 'source' }
    setChosenPlace(null)
    const field = sourceField.current
    if (places.asking() && field && field.selectionEnd > field.selectionStart) places.chosen()
  }, [places])
  // The page changed under a chosen place: the element there is read again.
  useEffect(() => {
    const now = chosen.current
    if (now?.kind === 'place') void now.place.then((place) => { if (chosen.current === now) choosePlace(place.point) })
  }, [source, choosePlace])
  /** The source's selection as a thread's anchor: its range, or the word at the caret; null for neither. */
  const sourceAnchor = useCallback((): { anchor: CommentAnchor; range: FieldRange } | null => {
    const field = sourceField.current
    if (!field) return null
    const raw = visible.current
    const text = field.value
    let [a, b] = [Math.min(field.selectionStart, field.selectionEnd), Math.max(field.selectionStart, field.selectionEnd)]
    if (a === b) {
      const word = /[\p{L}\p{N}_-]+/gu
      const found = [...text.matchAll(word)].find((match) => match.index <= a && a <= match.index + match[0].length)
      if (!found) return null
      ;[a, b] = [found.index, found.index + found[0].length]
    }
    const quote = [...raw.slice(fileOffset(raw, a), fileOffset(raw, b))].slice(0, MAX_QUOTE).join('')
    if (!quote.trim()) return null
    const line = text.slice(0, a).split('\n').length
    return {
      anchor: { ids: ['page'], field: 'source', range: { start: charOffset(raw, a), end: charOffset(raw, b) }, quote, label: editor.t('commentLine', { line }) },
      range: { start: a, end: b },
    }
  }, [editor])
  const commentOptions = useMemo<CommentsOptions>(() => ({
    markerVariant: (anchor) => anchor.field === 'source' ? 'range' : 'pin',
    markers: 'kit',
    selectionAnchor: async () => {
      const chosenAnchor = async (): Promise<CommentAnchor | null> => {
        const now = chosen.current
        if (now?.kind === 'place') {
          const place = await now.place
          setCommentPending({ place })
          return placeAnchor(place, editor.t('commentPoint'))
        }
        const fromSource = now?.kind === 'source' ? sourceAnchor() : null
        if (fromSource) {
          setCommentPending({ range: fromSource.range })
          return fromSource.anchor
        }
        return null
      }
      // Nothing chosen: the person presses a place on the page or selects source text (or cancels).
      return (await chosenAnchor()) ?? ((await places.ask()) ? chosenAnchor() : null)
    },
    onActivate: (thread) => {
      const range = sourceRange(thread.anchor as CommentAnchor, visible.current)
      if (range) {
        revealSource.current?.(range)
        return
      }
      const spot = pinSpot(thread.anchor)
      const view = views.get()
      if (spot && view && view.zoom > 0) canvas.current?.panTo(spot.x - view.width / view.zoom / 2, spot.y - view.height / view.zoom / 2)
    },
  }), [views, editor, sourceAnchor, places])
  // The place of a comment being written stays marked until its field closes (H4).
  useEffect(() => {
    if (!commentPending) return
    let seen = false
    const check = () => {
      const open = document.querySelector('[data-testid$="-comments-panel-composer-input"]') !== null
      if (open) seen = true
      else if (seen) setCommentPending(null)
    }
    check()
    const observer = new MutationObserver(check)
    observer.observe(document.body, { childList: true, subtree: true })
    const timer = window.setTimeout(() => { if (!seen) setCommentPending(null) }, 3000)
    return () => {
      observer.disconnect()
      window.clearTimeout(timer)
    }
  }, [commentPending])

  const [found, setFound] = useState<SourceMatch | null>(null)
  const findOptions = useMemo<FindOptionsOfKit>(() => ({
    onMatch: (match) => {
      const { start, end } = match ?? {}
      const source = session.doc ? describe(session.doc.info).source : null
      // The engine counts characters (Unicode scalar values); the source box counts UTF-16 units.
      setFound(source !== null && typeof start === 'number' && typeof end === 'number'
        ? { start: utf16Offset(source, start), end: utf16Offset(source, end), source } : null)
    },
    // Mod+F puts the source's selected text in the find field.
    selectionText: () => {
      const field = sourceField.current
      const text = field ? field.value.slice(field.selectionStart, field.selectionEnd) : ''
      return text && !text.includes('\n') && text.length <= 200 ? text : null
    },
    // The bar closed: the keyboard goes back to the source, at the match it showed.
    onOpenChange: (open) => {
      if (!open) sourceField.current?.focus()
    },
  }), [session.doc])

  const exportOptions = useMemo(() => ({ fields: movieFields(moviePictures, t) }), [moviePictures, t])

  // The files the page links beside it, read from the workspace through the host (pageFiles.ts):
  // each source asks for each file once; a stylesheet handed over may link more.
  const triedFiles = useRef<{ source: string | null; tried: Set<string> }>({ source: null, tried: new Set() })
  useEffect(() => {
    let current = true
    const doc = session.doc
    if (doc && !pending) {
      const source = describe(doc.info).source
      if (triedFiles.current.source !== source) triedFiles.current = { source, tried: new Set() }
      const { tried } = triedFiles.current
      void (async () => {
        while (current && await loadPageFiles(doc, editor.host, tried).catch(() => false)) await canvas.current?.retryRender()
        const items = await doc.check()
        if (current) setDiagnostics(items.map(shown))
        const pictures = await doc.invoke<number>('moviePictures')
        if (current) setMoviePictures(pictures)
      })().catch((error: unknown) => { if (current) setDiagnostics([String(error)]) })
    }
    return () => { current = false }
  }, [session.doc, session.change.revision, pending])
  // A font that came may lay the page out longer, and its movie with it.
  useEffect(() => {
    const doc = session.doc
    if (!doc) return
    let current = true
    const stop = doc.onResources(() => {
      void doc.invoke<number>('moviePictures').then((pictures) => { if (current) setMoviePictures(pictures) }, () => undefined)
    })
    return () => { current = false; stop() }
  }, [session.doc, setMoviePictures])

  useEffect(() => {
    if (!session.doc) return
    const doc = session.doc
    let stopped = false
    let timer: ReturnType<typeof setTimeout>
    let last = performance.now()
    let checked = 0
    let unchecked = false
    const tick = async () => {
      let changed = false
      try {
        // The page's clock keeps up with the person's, however long the last picture took.
        const now = performance.now()
        const duration = Math.min(1000, Math.max(1, Math.round(now - last)))
        last = now
        const { height, width } = doc
        const result = await session.run('preview.advance', { duration }, null, { refresh: 'none' })
        changed = !!result && JSON.parse(result).changed === true
        if (!stopped && changed) {
          // A script that made the page longer: the scrolling and the scrollbars follow.
          if (doc.width !== width || doc.height !== height) resized((count) => count + 1)
          await canvas.current?.retryRender()
          unchecked = true
        }
        // An animation changes the picture many times a second, its messages hardly ever.
        if (!stopped && unchecked && (!changed || performance.now() - checked >= CHECK_EVERY_MS)) {
          unchecked = false
          const items = await doc.check()
          checked = performance.now()
          if (!stopped) setDiagnostics(items.map(shown))
        }
      } catch (error) {
        if (!stopped) setDiagnostics([String(error)])
        return
      }
      if (!stopped) timer = setTimeout(() => void tick(), changed ? MOVING_MS : RESTING_MS)
    }
    timer = setTimeout(() => void tick(), RESTING_MS)
    return () => { stopped = true; clearTimeout(timer) }
  }, [session.doc, session.run])

  const previewTool: KitTool = {
    // While New Comment asks for a place, the pointer says a press places it.
    id: 'Interact', cursor: placing ? 'crosshair' : 'default',
    begin: (start) => ({ end: (point) => {
      if (Math.hypot(point.clientX - start.clientX, point.clientY - start.clientY) > 4) return
      // The place pressed is what a new comment goes on (H1); the page's scripts get the click,
      // unless the press answers New Comment's request for a place.
      const onPage = point.x >= 0 && point.y >= 0 && point.x <= pageWidth && point.y <= pageHeight
      if (places.asking() && !onPage) return
      choosePlace({ x: point.x, y: point.y })
      if (places.asking()) {
        places.chosen()
        return
      }
      void session.run('preview.click', { x: point.x, y: point.y }, null, { refresh: 'repaint' })
        .then(async () => {
          const items = await session.doc?.check()
          if (items) setDiagnostics(items.map(shown))
        })
        .catch((error: unknown) => editor.report(editor.t('previewFailed'), error))
    } }),
  }

  const changeSource = (value: string) => {
    if (composing.current) return
    const base = visible.current
    const next = inputSource(base, value)
    if (next === base) return
    visible.current = next
    setSource(next)
    inFlight.current += 1
    setPending(inFlight.current)
    const applied = typeSource('file.setSource', { source: next, base })
    pendingSource.current = applied
    void applied.catch((error: unknown) => {
      editor.report(editor.t('sourceFailed'), error)
    }).finally(() => {
      if (pendingSource.current === applied) pendingSource.current = Promise.resolve()
      inFlight.current -= 1
      setPending(inFlight.current)
    })
  }

  return (
    <EditorFrame autosave={!readOnly} commentOptions={commentOptions} tabs={tabs} defaultTab={EDIT_TAB} canvas={canvas} zoom={zoom} findOptions={findOptions} exportOptions={exportOptions} ownKeys={manifest.ui.keys}
      propertiesOptions={{ factLabels: (key) => key === 'Bytes' ? phrase(key) : undefined }}
      status={<span data-testid="html-status">{editor.t('limits')}</span>}>
      <PageReplacement doc={session.doc} replace={(source, base) => typeSource('file.setSource', { source, base })} />
      <HtmlPanes>
        <KitElement id="panel:source">
          <section className="html-source-panel" aria-label={editor.t('source')}>
            <SourceBox field={sourceField} source={source} found={found}>
              <textarea ref={sourceField} id="html-source" data-testid="html-source" aria-label={editor.t('source')} defaultValue="" readOnly={readOnly} disabled={!session.doc || !editor.commands.length}
                spellCheck={false} autoCapitalize="off" autoCorrect="off"
                onPointerDown={() => { dragging.current = true }}
                onPointerUp={chooseSource}
                onKeyUp={(event) => { if (!event.metaKey && !event.ctrlKey && !event.altKey) chooseSource() }}
                onContextMenu={(event) => {
                  event.preventDefault()
                  chooseSource()
                  setMenu({ at: { x: event.clientX, y: event.clientY }, where: 'source' })
                }}
                onCompositionStart={() => { composing.current = true }}
                onCompositionEnd={event => {
                  composing.current = false
                  changeSource(event.currentTarget.value)
                  settle(n => n+1)
                }}
                onChange={(event) => changeSource(event.target.value)}
                onKeyDown={(event) => {
                  // A read-only field has nothing to delete: Backspace there is no browser's "go back"
                  // (WebKit leaves the page for the one before it).
                  if (readOnly && event.key === 'Backspace' && !event.nativeEvent.isComposing) {
                    event.preventDefault()
                    return
                  }
                  // New Comment's key (Cmd/Ctrl+Alt+M), which the frame does not take from a text field.
                  if (event.altKey && (event.metaKey || event.ctrlKey) && !event.shiftKey && event.code === 'KeyM' && startComment.current) {
                    event.preventDefault()
                    event.stopPropagation()
                    chooseSource()
                    startComment.current()
                    return
                  }
                  if (composing.current || event.nativeEvent.isComposing || event.altKey || !(event.metaKey || event.ctrlKey)) return
                  const key = event.key.toLowerCase()
                  // Mod+C copies the selected source in a read-only field too: the browser's own copy,
                  // run here because WebKit runs no key's editing command in a field that cannot edit.
                  if (readOnly && key === 'c' && !event.shiftKey) {
                    event.preventDefault()
                    document.execCommand('copy')
                    return
                  }
                  if (key === 'z' || (key === 'y' && event.ctrlKey)) {
                    event.preventDefault()
                    if (!readOnly) void runWhenEnabled(key === 'y' || event.shiftKey ? 'edit.redo' : 'edit.undo')
                  } else if (key === 's') {
                    event.preventDefault()
                    if (!readOnly && !ui.state('action:save').denied) void editor.save()
                  }
                }} />
              <SourcePresence field={sourceField} source={source} />
              <SourceComments field={sourceField} source={source} pending={commentPending?.range ?? null} beside={beside} onBeside={setBeside} onNew={chooseSource} reveal={revealSource} start={startComment} />
            </SourceBox>
          </section>
        </KitElement>
        <section className="html-preview-panel" data-placing={placing || undefined} aria-label={editor.t('preview')} ref={previewPanel} data-testid="html-preview-panel" data-picture={pageWidth > 0 ? `${pageWidth} ${pageHeight}` : undefined}
          onContextMenu={(event) => {
            // New Comment at the place pressed (H3): the place is chosen as a press chooses it.
            const surface = previewPanel.current?.querySelector('[data-testid="html-preview"]')?.getBoundingClientRect()
            const view = views.get()
            if (!surface || !view || !(view.zoom > 0)) return
            event.preventDefault()
            const point = { x: view.x + (event.clientX - surface.left) / view.zoom, y: view.y + (event.clientY - surface.top) / view.zoom }
            if (point.x >= 0 && point.y >= 0 && point.x <= pageWidth && point.y <= pageHeight) choosePlace(point)
            setMenu({ at: { x: event.clientX, y: event.clientY }, where: 'preview' })
          }}>
          <KitDocumentCanvas tool={previewTool} canvas={canvas} viewMemory={viewMemory} testId="html-preview" initialArea={initialArea} panBounds={panBounds} onView={(view) => {
            setZoom(view.zoom)
            views.set(view)
            if (viewMemory.current && view.width > 0 && view.height > 0) setLaidOut(true)
            kept.moved()
            // The view, for the scroll test's checks (zoom and the document point at the top left).
            previewPanel.current?.setAttribute('data-view', `${view.zoom} ${view.x} ${view.y}`)
          }}>
            <CommentPins views={views} chosen={chosenPlace} pending={commentPending?.place ?? null} beside={beside} onBeside={setBeside} elementAt={elementAt} />
            <CommentPlacePrompt places={places} />
            <CanvasScrollbars views={views} content={(view) => pageScrollArea(pageWidth, pageHeight, view.zoom)} canvas={canvas} />
          </KitDocumentCanvas>
          {/* Only while the page has diagnostics: with none, the preview keeps the whole height. */}
          {diagnostics.length > 0 && (
            <div className="html-diagnostics" data-testid="html-diagnostics" role="status">
              {diagnostics.map((item, index) => <div key={`${index}:${item}`}>{item}</div>)}
            </div>
          )}
        </section>
      </HtmlPanes>
      <CommentKeyboard field={sourceField} />
      <HtmlContextMenu menu={menu} onClose={() => setMenu(null)} field={sourceField} readOnly={readOnly} />
    </EditorFrame>
  )
}

/** What a new comment goes on: the source's selection (read when the comment starts), or a place pressed on the page. */
type Chosen = { kind: 'source' } | { kind: 'place'; place: Promise<PagePlace> } | null
/** The longest quote of the source a new thread carries (the engine's `MAX_QUOTE`). */
const MAX_QUOTE = 2000
type ContextMenuAt = { at: { x: number; y: number }; where: 'source' | 'preview' }

/**
 * The right-click menu of the source and of the preview: New Comment on what the press chose
 * (H3), and in the source the clipboard's Cut, Copy and Paste (the field's own menu is replaced).
 */
function HtmlContextMenu({ menu, onClose, field, readOnly }: { menu: ContextMenuAt | null; onClose: () => void; field: { current: HTMLTextAreaElement | null }; readOnly: boolean }) {
  const comments = useFrameComments()
  const editor = useKitEditor()
  // New Comment's field takes the keyboard: the menu does not give it back to what had it.
  const starting = useRef(false)
  const opened = useRef<ContextMenuAt | null>(null)
  if (!menu) return null
  if (opened.current !== menu) {
    opened.current = menu
    starting.current = false
  }
  const area = field.current
  const selected = !!area && area.selectionEnd > area.selectionStart
  const edit = (command: 'cut' | 'copy') => {
    area?.focus()
    document.execCommand(command)
  }
  const paste = () => {
    if (!area) return
    void (async () => {
      const text = await navigator.clipboard.readText()
      area.focus()
      document.execCommand('insertText', false, text)
    })().catch((error: unknown) => editor.report(editor.t('pasteFailed'), error))
  }
  const commenting = !!comments?.canComment
  if (menu.where === 'preview' && !commenting) return null
  return (
    <ContextMenu at={menu.at} onClose={onClose} returnFocus={() => (starting.current ? null : undefined)}
      label={editor.t(menu.where === 'source' ? 'source' : 'preview')} testId="html-context-menu">
      {commenting && <MenuItem label={editor.t('commonNewComment')} shortcut="Cmd+Alt+M" testId="html-context-menu-comment" onSelect={() => {
        starting.current = true
        comments.startNew()
      }} />}
      {menu.where === 'source' && commenting && <MenuSeparator />}
      {menu.where === 'source' && <>
        <MenuItem label={editor.t('commonCut')} disabled={readOnly || !selected} onSelect={() => edit('cut')} testId="html-context-menu-cut" />
        <MenuItem label={editor.t('commonCopy')} disabled={!selected} onSelect={() => edit('copy')} testId="html-context-menu-copy" />
        <MenuItem label={editor.t('commonPaste')} disabled={readOnly || !navigator.clipboard?.readText} onSelect={paste} testId="html-context-menu-paste" />
      </>}
    </ContextMenu>
  )
}

/** The source and the preview side by side. */
function HtmlPanes({ children }: { children: ReactNode }) {
  return <div className="html-editor">{children}</div>
}

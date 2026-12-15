import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import {
  Button, Dialog, NumberField, toast, EditorFrame, KitDocumentCanvas, KitEditorProvider, KitElement,
  catalogTabs, createKitStrings, fileTab, kitLeases, useKitEditor, useKitEditorState, useKitSession, useUi, withObjectLease, withPhrases,
  type CommentsOptions, type FindOptionsOfKit, type HostConnection, type KitCanvasHandle, type KitEngineInfo, type KitTool, type KitViewState,
} from '@kition/sdk/editor'
import manifest from '../../kit.json'
import { SourceBox, type SourceMatch } from './SourceBox'
import { displayed, inputSource, updateField, utf16Offset } from './sourceText'
import { PageReplacement } from './PageReplacement'
import { SourcePresence } from './SourcePresence'
import { EDIT_TAB, htmlMenus } from './menus'
import { CanvasScrollbars, createViewStore, pageScrollArea } from './CanvasScrollbars'
import { planLease } from './leases'
import { CommentPins, pinSpot, viewAnchor } from './CommentPins'
import { useHtmlViewState } from './viewState'
import { loadPageFiles } from './pageFiles'

type HtmlState = { source: string }
const describe = (info: KitEngineInfo): HtmlState => ({ source: String(info.inspected.source ?? '') })
const catalogs = {
  'en-US': {
    movieTitle: 'Export MP4…', movieInfo: 'Render a silent movie from page load. Preview clicks are not recorded.', movieSeconds: 'Seconds', movieFps: 'Frames per second', movieWrite: 'Export MP4', movieCancel: 'Cancel', movieBusy: 'Rendering…', movieDone: 'Exported {name}',
    source: 'HTML source', preview: 'Preview', limits: 'HTML, CSS and JavaScript preview', previewFailed: 'Could not update preview', verticalScroll: 'Vertical scroll', horizontalScroll: 'Horizontal scroll', sourceFailed: 'Could not update HTML',
    // Why a change was not made while others edit the page (leases.ts).
    leaseHeld: '{name} is editing this page', leaseHeldSomeone: 'Someone else is editing this page',
    leaseUnreachable: 'The other editors cannot be reached: the page cannot be replaced until the connection is back',
    leaseUnplanned: 'This change cannot be coordinated with the other editors, so it was not made',
    // A new comment thread's place: the middle of the preview's view.
    commentPoint: 'A point on the page',
  },
  'zh-CN': {
    movieTitle: '导出 MP4…', movieInfo: '从页面加载时开始渲染静音视频，不录制预览中的点击。', movieSeconds: '时长（秒）', movieFps: '每秒帧数', movieWrite: '导出 MP4', movieCancel: '取消', movieBusy: '正在渲染…', movieDone: '已导出 {name}',
    source: 'HTML 源代码', preview: '预览', limits: 'HTML、CSS 和 JavaScript 预览', previewFailed: '无法更新预览', verticalScroll: '垂直滚动', horizontalScroll: '水平滚动', sourceFailed: '无法更新 HTML',
    leaseHeld: '{name} 正在编辑这个页面', leaseHeldSomeone: '有人正在编辑这个页面',
    leaseUnreachable: '连不上其他编辑者：连接恢复前不能替换这个页面',
    leaseUnplanned: '这个修改无法和其他编辑者协调，所以没有执行',
    commentPoint: '页面上的一点',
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
    Bytes: '字节数',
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

/** The commands that write only comment threads (kit.json `collaboration.comments.commands`): a commenter runs them. */
const COMMENT_COMMANDS = manifest.collaboration.comments.commands

/** Whether each of the engine's commands writes, from its catalogue: read once per page. */
type Writes = { current: Map<string, boolean> }
const writesOf = (writes: Writes) => (command: string) => writes.current.get(command)

export function App({ host }: { host: HostConnection }) {
  const engine = useMemo(() => ({ kitId: manifest.id, base: new URL('./engine/', document.baseURI).href, module: 'kition_html_kit', documentClass: 'HtmlDocument', commentCommands: COMMENT_COMMANDS, sharedComments: manifest.collaboration.comments.shared }), [])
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
  // The page opens with the replica the host stored for it (capability `replica`) and the editor
  // writes it back on each save. A file changed outside Kition does not start the history over: the
  // engine writes what the file holds now on the stored replica as one `import` change
  // (`openWithReplica`, UI-R1).
  const base = useKitSession(host, engine, describe, sessionOptions)
  useEffect(() => {
    if (!base.doc) return
    let current = true
    void base.doc.commands().then((list) => { if (current) writes.current = new Map(list.map((command) => [command.id, command.mutates])) })
    return () => { current = false }
  }, [base.doc])
  const t = useMemo(() => createKitStrings(catalogs, host.init.locale), [host])
  const pendingSource = useRef<Promise<unknown>>(Promise.resolve())
  // A command takes the lease its plan names while it runs; one that writes with no plan is refused
  // while a host coordinates leases (L4). Typing goes straight to the engine (`typeSource`): it merges as text.
  const run = useCallback<Session['run']>(async (command, params = {}, ...rest) => {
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
  }, [base.run, host, t])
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
  return <KitEditorProvider editor={editor}><HtmlEditor session={session} typeSource={base.run} pendingSource={pendingSource} keptView={keptView} /></KitEditorProvider>
}

type Session = ReturnType<typeof useKitSession<HtmlState>>

function HtmlEditor({ session, typeSource, pendingSource, keptView }: { session: Session; typeSource: Session['run']; pendingSource: { current: Promise<unknown> }; keptView: { current: (() => KitViewState | undefined) | null } }) {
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
  const [laidOut, setLaidOut] = useState(false)
  const pageSize = useMemo(() => ({ width: pageWidth, height: pageHeight }), [pageWidth, pageHeight])
  const kept = useHtmlViewState(editor.host, session.doc, canvas, pageSize, laidOut)
  keptView.current = kept.current
  const [source, setSource] = useState('')
  const [pending, setPending] = useState(0)
  const inFlight = useRef(0)
  const [diagnostics, setDiagnostics] = useState<string[]>([])
  const sourceField = useRef<HTMLTextAreaElement>(null)
  // File (KitCommon CM-S1: Properties…, from the engine's file.properties), then Edit.
  const { byId, host, t, phrase } = editor
  const [movie, setMovie] = useState(false)
  const tabs = useMemo(() => [fileTab({ byId, host, t }, {
    own: [{ label: t('movieTitle'), command: 'kit:file.export' }],
    onKitCommand: (command) => { if (command === 'kit:file.export') setMovie(true) },
  }), ...catalogTabs(htmlMenus(t), { phrase })], [byId, host, t, phrase])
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

  // Comments (KitCommon CM-C): the frame's button and panel over the engine's `comment.*`; a new
  // thread goes at the middle of the preview's view; a thread double-clicked in the panel brings
  // its point to the middle of the view.
  const commentOptions = useMemo<CommentsOptions>(() => ({
    markerVariant: () => 'pin',
    selectionAnchor: () => viewAnchor(views.get(), pageWidth, pageHeight, editor.t('commentPoint')),
    onActivate: (thread) => {
      const spot = pinSpot(thread.anchor)
      const view = views.get()
      if (spot && view && view.zoom > 0) canvas.current?.panTo(spot.x - view.width / view.zoom / 2, spot.y - view.height / view.zoom / 2)
    },
  }), [views, pageWidth, pageHeight, editor])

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
      })().catch((error: unknown) => { if (current) setDiagnostics([String(error)]) })
    }
    return () => { current = false }
  }, [session.doc, session.change.revision, pending])

  useEffect(() => {
    if (!session.doc) return
    let stopped = false
    let timer: ReturnType<typeof setTimeout>
    const tick = async () => {
      try {
        const result = await session.run('preview.advance', { duration: 100 }, null, { refresh: 'none' })
        if (!stopped && result && JSON.parse(result).changed) {
          await canvas.current?.retryRender()
          const items = await session.doc!.check()
          if (!stopped) setDiagnostics(items.map(shown))
        }
      } catch (error) {
        if (!stopped) setDiagnostics([String(error)])
        return
      }
      if (!stopped) timer = setTimeout(() => void tick(), 100)
    }
    timer = setTimeout(() => void tick(), 100)
    return () => { stopped = true; clearTimeout(timer) }
  }, [session.doc, session.run])

  const previewTool: KitTool = {
    id: 'Interact', cursor: 'default',
    begin: (start) => ({ end: (point) => {
      if (Math.hypot(point.clientX - start.clientX, point.clientY - start.clientY) > 4) return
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
    <EditorFrame autosave={!readOnly} commentOptions={commentOptions} tabs={tabs} defaultTab={EDIT_TAB} canvas={canvas} zoom={zoom} findOptions={findOptions} ownKeys={manifest.ui.keys}
      propertiesOptions={{ factLabels: (key) => key === 'Bytes' ? phrase(key) : undefined }}
      status={<span data-testid="html-status">{editor.t('limits')}</span>}>
      {movie && <MovieDialog onClose={() => setMovie(false)} write={async (seconds, fps) => {
        await pendingSource.current
        const doc = session.doc
        if (!doc) throw new Error(t('previewFailed'))
        const base = host.init.document.path.replace(/\.html?$/i, '')
        const bytes = await doc.invoke<Uint8Array>('renderMp4', Math.round(seconds * 1000), fps)
        const written = await host.exportFile(base + '.mp4', bytes)
        toast('success', t('movieDone', { name: written.split('/').pop() ?? written }))
      }} />}
      <PageReplacement doc={session.doc} replace={(source, base) => typeSource('file.setSource', { source, base })} />
      <HtmlPanes>
        <KitElement id="panel:source">
          <section className="html-source-panel" aria-label={editor.t('source')}>
            <SourceBox field={sourceField} source={source} found={found}>
              <textarea ref={sourceField} id="html-source" data-testid="html-source" aria-label={editor.t('source')} defaultValue="" readOnly={readOnly} disabled={!session.doc || !editor.commands.length}
                spellCheck={false} autoCapitalize="off" autoCorrect="off" maxLength={1024 * 1024}
                onPointerDown={() => { dragging.current = true }}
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
            </SourceBox>
          </section>
        </KitElement>
        <section className="html-preview-panel" aria-label={editor.t('preview')} ref={previewPanel} data-testid="html-preview-panel" data-picture={pageWidth > 0 ? `${pageWidth} ${pageHeight}` : undefined}>
          <KitDocumentCanvas tool={previewTool} canvas={canvas} testId="html-preview" panBounds={panBounds} onView={(view) => {
            setZoom(view.zoom)
            views.set(view)
            setLaidOut(true)
            kept.moved()
            // The view, for the scroll test's checks (zoom and the document point at the top left).
            previewPanel.current?.setAttribute('data-view', `${view.zoom} ${view.x} ${view.y}`)
          }}>
            <CommentPins views={views} />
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
    </EditorFrame>
  )
}

/** The source and the preview side by side. */
function HtmlPanes({ children }: { children: ReactNode }) {
  return <div className="html-editor">{children}</div>
}

function MovieDialog({ onClose, write }: { onClose: () => void; write: (seconds: number, fps: number) => Promise<void> }) {
  const { t } = useKitEditor()
  const [duration, setDuration] = useState(3)
  const [fps, setFps] = useState(24)
  const [busy, setBusy] = useState(false)
  const [failure, setFailure] = useState('')
  const save = async () => {
    if (busy) return
    setBusy(true)
    setFailure('')
    try {
      await write(duration, fps)
      onClose()
    } catch (error) {
      setFailure(String(error))
      setBusy(false)
    }
  }
  return <Dialog title={t('movieWrite')} onClose={() => { if (!busy) onClose() }} testId="html-movie" actions={<>
    <Button disabled={busy} onClick={onClose}>{t('movieCancel')}</Button>
    <Button disabled={busy} onClick={() => void save()}>{t(busy ? 'movieBusy' : 'movieWrite')}</Button>
  </>}>
    <p>{t('movieInfo')}</p>
    <NumberField label={t('movieSeconds')} value={duration} min={0.1} max={60} step={0.1} disabled={busy} onChange={(value, final) => final && setDuration(value)} />
    <NumberField label={t('movieFps')} value={fps} min={1} max={60} step={1} disabled={busy} onChange={(value, final) => final && setFps(Math.round(value))} />
    {failure && <p role="alert">{failure}</p>}
  </Dialog>
}

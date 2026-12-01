import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import {
  EditorFrame, KitDocumentCanvas, KitEditorProvider, KitElement,
  catalogTabs, createKitStrings, fileTab, useKitEditor, useKitEditorState, useKitSession, useUi, withPhrases,
  type HostConnection, type KitCanvasHandle, type KitEngineInfo, type KitTool,
} from '@kition/sdk/editor'
import { EDIT_TAB, htmlMenus } from './menus'
import { CanvasScrollbars, createViewStore, pageScrollArea } from './CanvasScrollbars'

type HtmlState = { source: string }
const describe = (info: KitEngineInfo): HtmlState => ({ source: String(info.inspected.source ?? '') })
const catalogs = {
  'en-US': { source: 'HTML source', preview: 'Preview', limits: 'HTML, CSS and JavaScript preview', noDiagnostics: 'No rendering diagnostics', previewFailed: 'Could not update preview', verticalScroll: 'Vertical scroll', horizontalScroll: 'Horizontal scroll', sourceFailed: 'Could not update HTML' },
  'zh-CN': {
    source: 'HTML 源代码', preview: '预览', limits: 'HTML、CSS 和 JavaScript 预览', noDiagnostics: '没有渲染诊断', previewFailed: '无法更新预览', verticalScroll: '垂直滚动', horizontalScroll: '水平滚动', sourceFailed: '无法更新 HTML',
  },
}
/**
 * The Chinese of the English names the frame draws through the editor's `phrase`: the menus'
 * labels (`menus.ts`), the engine's command titles (`commands()` in kition-html-kit), and the
 * labels of the facts `file.properties` answers.
 */
const PHRASES = {
  'zh-CN': {
    Edit: '编辑', 'Replace HTML…': '替换 HTML…', 'Replace HTML': '替换 HTML', Undo: '撤销', Redo: '重做',
    'Click preview': '点击预览', 'Advance preview time': '推进预览时间', Inspect: '检查', 'Preview the page': '预览页面',
    Title: '标题', Bytes: '字节数', Characters: '字符数', Lines: '行数',
  },
}

/** The match `edit.find` or `edit.replace` shows: where it is in the source, in UTF-16 code units. */
type Found = { start: number; end: number }

/** The shown match of a find answer, or null when it shows none. */
function foundIn(answer: string | null): Found | null {
  try {
    const parsed = answer ? (JSON.parse(answer) as { start?: unknown; end?: unknown }) : null
    return parsed && typeof parsed.start === 'number' && typeof parsed.end === 'number' ? { start: parsed.start, end: parsed.end } : null
  } catch {
    return null
  }
}

export function App({ host }: { host: HostConnection }) {
  const manifest = useMemo(() => ({ kitId: 'kit.html', base: new URL('./engine/', document.baseURI).href, module: 'kition_html_kit', documentClass: 'HtmlDocument' }), [])
  // The page opens with the replica the host stored for it (capability `replica`) and the editor
  // writes it back on each save. A file changed outside Kition does not start the history over: the
  // engine writes what the file holds now on the stored replica as one `import` change
  // (`openWithReplica`, UI-R1).
  const base = useKitSession(host, manifest, describe)
  const pendingSource = useRef<Promise<unknown>>(Promise.resolve())
  // The frame's find bar runs `edit.find` and `edit.replace` through the session; the match each
  // shows is selected in the source field.
  const [found, setFound] = useState<Found | null>(null)
  const baseRun = base.run
  const run = useCallback<typeof baseRun>(async (command, ...rest) => {
    const answer = await baseRun(command, ...rest)
    if (command === 'edit.find' || command === 'edit.replace') {
      const shown = foundIn(answer)
      if (shown) setFound(shown)
    }
    return answer
  }, [baseRun])
  const session = {
    ...base,
    run,
    save: async () => {
      await pendingSource.current
      return base.save()
    },
  }
  const t = useMemo(() => createKitStrings(catalogs, host.init.locale), [host])
  const phrase = useMemo(() => withPhrases((english) => english, PHRASES, host.init.locale), [host])
  const editor = useKitEditorState(session, host, t, 'html', phrase)
  return <KitEditorProvider editor={editor}><HtmlEditor session={session} pendingSource={pendingSource} found={found} /></KitEditorProvider>
}

type Session = ReturnType<typeof useKitSession<HtmlState>>

function HtmlEditor({ session, pendingSource, found }: { session: Session; pendingSource: { current: Promise<unknown> }; found: Found | null }) {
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
  const [source, setSource] = useState('')
  const [pending, setPending] = useState(0)
  const inFlight = useRef(0)
  const [diagnostics, setDiagnostics] = useState<string[]>([])
  const sourceField = useRef<HTMLTextAreaElement>(null)
  // File (KitCommon CM-S1: Properties…, from the engine's file.properties), then Edit.
  const { byId, host, t, phrase } = editor
  const tabs = useMemo(() => [fileTab({ byId, host, t }), ...catalogTabs(htmlMenus(t), { phrase })], [byId, host, t, phrase])
  const readOnly = editor.host.readOnly || ui.state('command:file.setSource', ['Edit']).denied

  // Local typing stays in the field until every queued command has reached the engine.
  // Agent edits, undo, and a clean on-disk reload then update it from the same session.
  // This effect runs after its render, and keys may arrive in between, so it reads what is current
  // when it runs, not what its render saw: the count from the ref (a key typed since has sent a
  // newer source), the source from the engine's `info` (the render's state may be an older
  // answer). Read from the render, the engine's older answer replaced the newest typing.
  useEffect(() => {
    if (inFlight.current === 0) setSource(session.doc ? describe(session.doc.info).source : '')
  }, [session.doc, session.state?.source, session.change.revision, pending])

  // The match the find bar shows, selected in the source field and scrolled to, once the field holds
  // the engine's source (after a replace, its new source); then the person's typing is left alone.
  const selected = useRef<Found | null>(null)
  useEffect(() => {
    const field = sourceField.current
    if (!field || !found || selected.current === found) return
    if (field.value !== (session.doc ? describe(session.doc.info).source : '') || found.end > field.value.length) return
    selected.current = found
    field.setSelectionRange(found.start, found.end)
    const line = field.value.slice(0, found.start).split('\n').length - 1
    const height = Number.parseFloat(getComputedStyle(field).lineHeight) || 20
    field.scrollTop = Math.max(0, line * height - field.clientHeight / 3)
  }, [found, source, session.doc, session.change.revision])
  const findOptions = useMemo(() => ({
    // Mod+F puts the source's selected text in the find field.
    selectionText: () => {
      const field = sourceField.current
      const text = field ? field.value.slice(field.selectionStart, field.selectionEnd) : ''
      return text && !text.includes('\n') && text.length <= 200 ? text : null
    },
    // The bar closed: the keyboard goes back to the source, at the match it showed.
    onOpenChange: (open: boolean) => {
      if (!open) sourceField.current?.focus()
    },
  }), [])

  useEffect(() => {
    let current = true
    if (session.doc && !pending) {
      void session.doc.check().then((items) => {
        if (current) setDiagnostics(items.map((item) => `${item.code}: ${item.message}`))
      }).catch((error: unknown) => { if (current) setDiagnostics([String(error)]) })
    }
    return () => { current = false }
  }, [session.doc, session.change.revision, pending])

  useEffect(() => {
    if (!session.doc) return
    let stopped = false
    let timer: ReturnType<typeof setTimeout>
    const tick = async () => {
      try {
        const result = await session.run('preview.advance', { millis: 100 }, null, { refresh: 'none' })
        if (!stopped && result && JSON.parse(result).changed) {
          await canvas.current?.retryRender()
          const items = await session.doc!.check()
          if (!stopped) setDiagnostics(items.map((item) => `${item.code}: ${item.message}`))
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
          if (items) setDiagnostics(items.map((item) => `${item.code}: ${item.message}`))
        })
        .catch((error: unknown) => editor.report(editor.t('previewFailed'), error))
    } }),
  }

  const changeSource = (next: string) => {
    setSource(next)
    inFlight.current += 1
    setPending(inFlight.current)
    const applied = session.run('file.setSource', { source: next })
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
    <EditorFrame tabs={tabs} defaultTab={EDIT_TAB} canvas={canvas} zoom={zoom} findOptions={findOptions} status={<span data-testid="html-status">{editor.t('limits')}</span>}>
      <HtmlPanes>
        <KitElement id="panel:source">
          <section className="html-source-panel" aria-label={editor.t('source')}>
            <label className="html-panel-heading" htmlFor="html-source">{editor.t('source')}</label>
            <textarea ref={sourceField} id="html-source" data-testid="html-source" value={source} readOnly={readOnly} disabled={!session.doc || !editor.commands.length}
              spellCheck={false} autoCapitalize="off" autoCorrect="off" maxLength={1024 * 1024}
              onChange={(event) => changeSource(event.target.value)}
              onKeyDown={(event) => {
                if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 's') {
                  event.preventDefault()
                  if (!readOnly && !ui.state('action:save').denied) void editor.save()
                }
              }} />
          </section>
        </KitElement>
        <section className="html-preview-panel" aria-label={editor.t('preview')} ref={previewPanel} data-testid="html-preview-panel" data-picture={pageWidth > 0 ? `${pageWidth} ${pageHeight}` : undefined}>
          <div className="html-panel-heading">{editor.t('preview')}</div>
          <KitDocumentCanvas tool={previewTool} canvas={canvas} testId="html-preview" panBounds={panBounds} onView={(view) => {
            setZoom(view.zoom)
            views.set(view)
            // The view, for the scroll test's checks (zoom and the document point at the top left).
            previewPanel.current?.setAttribute('data-view', `${view.zoom} ${view.x} ${view.y}`)
          }}>
            <CanvasScrollbars views={views} content={(view) => pageScrollArea(pageWidth, pageHeight, view.zoom)} canvas={canvas} />
          </KitDocumentCanvas>
          <div className="html-diagnostics" data-testid="html-diagnostics" role="status">
            {diagnostics.length ? diagnostics.map((item, index) => <div key={`${index}:${item}`}>{item}</div>) : editor.t('noDiagnostics')}
          </div>
        </section>
      </HtmlPanes>
    </EditorFrame>
  )
}

/** The source and the preview side by side. */
function HtmlPanes({ children }: { children: ReactNode }) {
  return <div className="html-editor">{children}</div>
}

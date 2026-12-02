import { useEffect, useRef, useState } from 'react'
import { useKitEditor, withObjectLease, type KitEngine } from '@kition/sdk/editor'
import { Button, Dialog, Textarea } from '@kition/tessera/ui'
import { inputSource } from './sourceText'

type Draft = { base: string; finish: (source?: string) => void }

/** Keep the page lease from opening Replace HTML through Apply, Cancel or document close. */
export function PageReplacement({ doc, replace }: { doc: KitEngine | null; replace: (source: string, base: string) => Promise<unknown> }) {
  const { opens, host, byId, enabled, phrase, t, report } = useKitEditor()
  const command = byId.get('file.setSource')
  const [draft, setDraft] = useState<Draft | null>(null)
  const field = useRef<HTMLTextAreaElement>(null)
  const current = useRef({ replace, enabled, report, t })
  current.current = { replace, enabled, report, t }
  useEffect(() => {
    if (!doc) return
    let closed = false, opening = false
    let cancel: (() => void) | undefined
    const unregister = opens('file.setSource', () => {
      if (opening || !current.current.enabled('file.setSource')) return
      opening = true
      void withObjectLease(host, 'page', async () => {
        if (closed) return
        const base = String(doc.info.inspected.source ?? '')
        const source = await new Promise<string | undefined>(finish => {
          cancel = () => finish(undefined)
          setDraft({ base, finish })
        })
        if (!closed) {
          setDraft(null)
          if (source !== undefined) await current.current.replace(source, base)
        }
      }).catch(error => current.current.report(current.current.t('sourceFailed'), error))
        .finally(() => { opening = false; cancel = undefined })
    })
    return () => { closed = true; cancel?.(); unregister(); setDraft(null) }
  }, [doc, host, opens])
  if (!draft || !command) return null
  return (
    <Dialog title={phrase(command.title)} onClose={() => draft.finish()} actions={<>
      <Button onClick={() => draft.finish()}>{t('cancel')}</Button>
      <Button variant="primary" data-testid="command-dialog-run" onClick={() => {
        if (field.current) draft.finish(inputSource(draft.base, field.current.value))
      }}>{t('run')}</Button>
    </>}>
      <Textarea ref={field} id="param-source" aria-label={t('source')} defaultValue={draft.base} rows={12} spellCheck={false} />
    </Dialog>
  )
}

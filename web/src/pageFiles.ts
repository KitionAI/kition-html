/**
 * The files a page links beside it (`<img src="photo.jpg">`, a stylesheet, a script, a font, a CSS
 * `url()`): the preview shows the ones in the workspace. The engine answers the files of the
 * page's folder it asked for and does not have (`missingResources`, paths under `/cases/`, the
 * page's folder in the preview); the editor reads each from the workspace through the host
 * (`host/read`) and hands it to the engine (`setResource`), which draws the page again with it.
 *
 * Only the page's folder and the folders below it: a reference that goes above the page's folder
 * (`../`), starts at a root (`/x.png`) or names another address is never read, and stays reported
 * missing, as does a file the workspace does not have. The bytes live in the open page's engine
 * only: a page opened again starts with none and reads them again.
 *
 * Bytes the host keeps (a picture an agent or another Kition tool added) are named
 * `kition-asset:<sha256>` instead (`KitModel` M30): the engine answers the ones it lacks
 * (`missingAssets`), the editor reads each from the host's asset store (`asset.get`, through the
 * SDK's `getAsset`) and hands it over (`setAsset`, which refuses bytes of another hash). An asset
 * the host does not hold, or a host without the asset service, leaves it reported missing.
 */
import { getAsset, type HostConnection } from '@kition/sdk/editor'

/** Where the preview places the page's folder (kition-html-kit `PAGE_FOLDER`). */
export const PAGE_FOLDER = '/cases/'

/** The folder of the workspace file at `path` (`''` at the root). */
const folderOf = (path: string) => path.split('/').filter(Boolean).slice(0, -1).join('/')

/**
 * The workspace path of the preview's `enginePath` (under `/cases/`, percent-encoded) for the page
 * at `documentPath`: in the page's folder or below it. `null` for anything else: a path outside
 * the page's folder, a part that is empty, `.` or `..` (also written encoded), or one that decodes
 * to a slash, a backslash or a control character.
 */
export function workspacePathOf(enginePath: string, documentPath: string): string | null {
  if (!enginePath.startsWith(PAGE_FOLDER)) return null
  const parts: string[] = []
  for (const raw of enginePath.slice(PAGE_FOLDER.length).split('/')) {
    let part: string
    try {
      part = decodeURIComponent(raw)
    } catch {
      return null
    }
    if (!part || part === '.' || part === '..' || /[/\\\u0000-\u001f]/.test(part)) return null
    parts.push(part)
  }
  if (!parts.length) return null
  const folder = folderOf(documentPath)
  return [...(folder ? [folder] : []), ...parts].join('/')
}

/** The open page's engine, as the editor reaches it. */
type Engine = { invoke<T = unknown>(name: string, ...args: unknown[]): Promise<T> }

/** The host as reading the page's files needs it. */
type Host = Pick<HostConnection, 'files' | 'init' | 'hasService' | 'service'>

/**
 * The files of the open page as its source is now: each is read at most once while the source stays
 * the same, whoever asks for it (the preview, an export), and everyone who asks waits for it.
 */
export class PageFiles {
  private engine: Engine | null = null
  private source = ''
  private reads = new Map<string, Promise<boolean>>()

  /**
   * Hands the engine the files it asks for that the workspace has, and the assets it asks for that
   * the host's asset store has; answers whether it was handed any, so the caller draws the page
   * again and asks once more (a stylesheet links fonts and pictures).
   */
  async load(engine: Engine, host: Host, source: string): Promise<boolean> {
    if (this.engine !== engine || this.source !== source) {
      this.engine = engine
      this.source = source
      this.reads = new Map()
    }
    const { reads } = this
    const once = (name: string, read: () => Promise<boolean>) => {
      const known = reads.get(name)
      if (known) return known
      const reading = read().catch(() => false)
      reads.set(name, reading)
      return reading
    }
    let handed = false
    for (const path of await engine.invoke<string[]>('missingResources')) {
      handed = await once(path, async () => {
        const file = workspacePathOf(path, host.init.document.path)
        if (!file || file === host.init.document.path) return false
        const read = await host.files.read(file)
        await engine.invoke('setResource', path, new Uint8Array(read.bytes))
        return true
      }) || handed
    }
    for (const reference of await engine.invoke<string[]>('missingAssets')) {
      handed = await once(reference, async () => {
        const asset = await getAsset(host, reference)
        return asset != null && await engine.invoke<boolean>('setAsset', reference, new Uint8Array(asset.bytes))
      }) || handed
    }
    return handed
  }

  /** {@link load} until the engine was handed every file it asks for that can be read. */
  async loadAll(engine: Engine, host: Host, source: string): Promise<void> {
    while (await this.load(engine, host, source));
  }
}

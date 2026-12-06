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

/**
 * Hands the engine the files it asks for that the workspace has, and the assets it asks for that
 * the host's asset store has, each at most once per `tried`
 * (the caller starts a new set when the source changes); answers whether it handed any over, so
 * the caller draws the page again and asks once more (a stylesheet links fonts and pictures).
 */
export async function loadPageFiles(engine: Engine, host: Pick<HostConnection, 'files' | 'init' | 'hasService' | 'service'>, tried: Set<string>): Promise<boolean> {
  const wanted = await engine.invoke<string[]>('missingResources')
  let loaded = false
  for (const path of wanted) {
    if (tried.has(path)) continue
    tried.add(path)
    const file = workspacePathOf(path, host.init.document.path)
    if (!file || file === host.init.document.path) continue
    const read = await host.files.read(file).catch(() => null)
    if (!read) continue
    await engine.invoke('setResource', path, new Uint8Array(read.bytes))
    loaded = true
  }
  for (const reference of await engine.invoke<string[]>('missingAssets')) {
    if (tried.has(reference)) continue
    tried.add(reference)
    const asset = await getAsset(host, reference).catch(() => null)
    if (!asset) continue
    loaded = (await engine.invoke<boolean>('setAsset', reference, new Uint8Array(asset.bytes)).catch(() => false)) || loaded
  }
  return loaded
}

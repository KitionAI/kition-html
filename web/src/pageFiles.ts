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
 *
 * A movie is made of the page run from its start, not of the preview: the engine says which files
 * that run asks for (`movieMissing`), and what is handed over for it (`setMovieFile`) leaves the
 * preview as it is ({@link loadMovieFiles}).
 */
import { getAsset, type HostConnection } from '@kition/base/editor'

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

/** How long an export waits for the files of its movie, all of them together, and how many it reads at once. */
const MOVIE_WAIT_MS = 10_000
const MOVIE_READS = 8

/** The bytes of a file a movie asks for, `name` as the engine gives it; `null` when the workspace or the host has none. */
async function movieFile(host: Pick<HostConnection, 'files' | 'init' | 'hasService' | 'service'>, name: string): Promise<Uint8Array | null> {
  if (name.startsWith('kition-asset:')) {
    const asset = await getAsset(host, name)
    return asset && new Uint8Array(asset.bytes)
  }
  const file = workspacePathOf(name, host.init.document.path)
  if (!file || file === host.init.document.path) return null
  return new Uint8Array((await host.files.read(file)).bytes)
}

/**
 * Hands the engine the files the movie of an export asks for, those that the files handed over ask
 * for among them, and answers the names of the ones the movie is made without: what the workspace
 * does not have, and what did not come in `wait` milliseconds. The next export asks for them again.
 */
export async function loadMovieFiles(
  engine: Engine, host: Pick<HostConnection, 'files' | 'init' | 'hasService' | 'service'>, params: Record<string, unknown>, wait = MOVIE_WAIT_MS,
): Promise<string[]> {
  const options = JSON.stringify({ duration: params.duration, fps: params.fps })
  const asked = new Set<string>()
  let late = false
  let timer: ReturnType<typeof setTimeout> | undefined
  const deadline = new Promise<void>((resolve) => {
    timer = setTimeout(() => {
      late = true
      resolve()
    }, wait)
  })
  try {
    for (;;) {
      const missing = await engine.invoke<string[]>('movieMissing', options)
      const wanted = missing.filter((name) => !asked.has(name))
      if (late || !wanted.length) return missing.map(shownName)
      for (const name of wanted) asked.add(name)
      const read = async () => {
        while (!late) {
          const name = wanted.shift()
          if (name === undefined) return
          const bytes = await movieFile(host, name).catch(() => null)
          // One over the limit for a page's files stays out, and is named with the missing ones.
          if (bytes && !late) await engine.invoke('setMovieFile', name, bytes).catch(() => undefined)
        }
      }
      await Promise.race([deadline, Promise.all(Array.from({ length: MOVIE_READS }, read))])
    }
  } finally {
    clearTimeout(timer)
  }
}

/** A file as the person reads it: beside the page, without the folder the preview places it in. */
function shownName(name: string): string {
  if (!name.startsWith(PAGE_FOLDER)) return name
  const path = name.slice(PAGE_FOLDER.length)
  try {
    return decodeURIComponent(path)
  } catch {
    return path
  }
}

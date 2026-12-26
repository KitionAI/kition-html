// An exported movie shows the files the page links, however long the workspace takes to read them:
// node tests/movie-files.mjs. The loader (src/pageFiles.ts) with an engine and a host of its own:
// everyone who asks for a file waits for the one read of it, a stylesheet's own files come too, and
// a file that cannot be read is asked for once and left out. No browser and no built engine.
import assert from 'node:assert/strict'
import { createServer } from 'vite'

const server = await createServer({
  configFile: new URL('../vite.config.ts', import.meta.url).pathname, root: new URL('..', import.meta.url).pathname,
  server: { middlewareMode: true }, appType: 'custom', logLevel: 'error', optimizeDeps: { noDiscovery: true },
})
try {
  const { PageFiles } = await server.ssrLoadModule('/src/pageFiles.ts')
  const handed = new Map()
  /** The page links a stylesheet and a missing picture; the stylesheet, once there, links a picture. */
  const engine = {
    invoke: async (name, path, bytes) => {
      if (name === 'missingAssets') return []
      if (name === 'missingResources') {
        return ['/cases/a%20page.css', '/cases/missing.png', ...(handed.has('/cases/a%20page.css') ? ['/cases/pics/dot.png'] : [])].filter((file) => !handed.has(file))
      }
      assert.equal(name, 'setResource')
      handed.set(path, new TextDecoder().decode(bytes))
      return undefined
    },
  }
  const reads = []
  const waiting = []
  const files = { 'web/a page.css': 'css', 'web/pics/dot.png': 'dot' }
  const host = {
    init: { document: { path: 'web/page.html' } },
    hasService: () => false,
    files: {
      read: async (path) => {
        reads.push(path)
        await new Promise((resolve) => waiting.push(resolve))
        if (!files[path]) throw new Error(`${path} is not in the workspace`)
        return { bytes: new TextEncoder().encode(files[path]) }
      },
    },
  }
  const settle = () => new Promise((resolve) => setTimeout(resolve, 5))

  const pageFiles = new PageFiles()
  // The preview asks for the page's files; the person exports before the workspace answered.
  const preview = pageFiles.load(engine, host, 'source')
  await settle()
  let exported = false
  const movie = pageFiles.loadAll(engine, host, 'source').then(() => { exported = true })
  while (!exported) {
    await settle()
    if (waiting.length) {
      assert.equal(exported, false, 'the movie waits for the file being read')
      waiting.shift()()
    }
  }
  await movie
  assert.equal(await preview, true, 'the preview is told to draw again')
  assert.deepEqual([...handed], [['/cases/a%20page.css', 'css'], ['/cases/pics/dot.png', 'dot']], 'the movie has the stylesheet and the picture it links')
  assert.deepEqual(reads, ['web/a page.css', 'web/missing.png', 'web/pics/dot.png'], 'each file is read once')

  // The same source asks for nothing again; a changed one does.
  assert.equal(await pageFiles.load(engine, host, 'source'), false)
  assert.equal(reads.length, 3)
  const changed = pageFiles.load(engine, host, 'another source')
  await settle()
  waiting.shift()()
  assert.equal(await changed, false)
  assert.equal(reads.at(-1), 'web/missing.png')
  console.log('PASS a movie waits for the files its page links')
} finally {
  await server.close()
}

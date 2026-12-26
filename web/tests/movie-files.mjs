// An exported movie shows the files the page asks for while it runs, however long the workspace takes
// to read them: node tests/movie-files.mjs. The loader (src/pageFiles.ts) with an engine and a host
// of its own: the files of a stylesheet come too, a file that cannot be read is asked for once and
// named, the reads run side by side, and one that does not come in time holds nothing up. No browser
// and no built engine.
import assert from 'node:assert/strict'
import { createServer } from 'vite'

const server = await createServer({
  configFile: new URL('../vite.config.ts', import.meta.url).pathname, root: new URL('..', import.meta.url).pathname,
  server: { middlewareMode: true }, appType: 'custom', logLevel: 'error', optimizeDeps: { noDiscovery: true },
})
try {
  const { loadMovieFiles } = await server.ssrLoadModule('/src/pageFiles.ts')
  const settle = () => new Promise((resolve) => setTimeout(resolve, 5))
  const FILES = { 'web/a page.css': 'css', 'web/pics/dot.png': 'dot' }

  /** The page links a stylesheet and a missing picture; the stylesheet, once there, links a picture. */
  const setUp = () => {
    const handed = new Map()
    const calls = []
    const engine = {
      invoke: async (name, ...args) => {
        calls.push(name)
        if (name === 'movieMissing') {
          assert.deepEqual(JSON.parse(args[0]), { duration: 1000, fps: 2 })
          return ['/cases/a%20page.css', '/cases/missing.png', 'https://example.org/far.png', ...(handed.has('/cases/a%20page.css') ? ['/cases/pics/dot.png'] : [])]
            .filter((file) => !handed.has(file))
        }
        assert.equal(name, 'setMovieFile', 'the preview is handed nothing')
        handed.set(args[0], new TextDecoder().decode(args[1]))
        return undefined
      },
    }
    const reads = []
    const waiting = []
    const host = {
      init: { document: { path: 'web/page.html' } },
      hasService: () => false,
      files: {
        read: async (path) => {
          reads.push(path)
          await new Promise((resolve) => waiting.push(resolve))
          if (!FILES[path]) throw new Error(`${path} is not in the workspace`)
          return { bytes: new TextEncoder().encode(FILES[path]) }
        },
      },
    }
    return { engine, host, handed, calls, reads, waiting }
  }
  const params = { format: 'mp4', duration: 1000, fps: 2 }

  {
    const { engine, host, handed, reads, waiting } = setUp()
    let missing = null
    const load = loadMovieFiles(engine, host, params).then((names) => { missing = names })
    await settle()
    assert.deepEqual(reads, ['web/a page.css', 'web/missing.png'], 'the files are read side by side, none outside the page\'s folder')
    while (missing === null) {
      await settle()
      if (waiting.length) {
        assert.equal(missing, null, 'the movie waits for the file being read')
        waiting.shift()()
      }
    }
    await load
    assert.deepEqual([...handed], [['/cases/a%20page.css', 'css'], ['/cases/pics/dot.png', 'dot']], 'the movie has the stylesheet and the picture it links')
    assert.deepEqual(reads, ['web/a page.css', 'web/missing.png', 'web/pics/dot.png'], 'each file is read once')
    assert.deepEqual(missing, ['missing.png', 'https://example.org/far.png'], 'and names what it is made without')
  }
  {
    // The workspace never answers: the movie is made without the files, and the next one asks again.
    const { engine, host, handed, reads, waiting } = setUp()
    const names = ['a page.css', 'missing.png', 'https://example.org/far.png']
    assert.deepEqual(await loadMovieFiles(engine, host, params, 50), names)
    for (const answer of waiting.splice(0)) answer()
    await settle()
    assert.equal(handed.size, 0, 'a file that comes too late is not handed over')
    assert.deepEqual(await loadMovieFiles(engine, host, params, 50), names)
    assert.equal(reads.filter((path) => path === 'web/a page.css').length, 2)
  }
  console.log('PASS a movie waits for the files its page asks for')
} finally {
  await server.close()
}

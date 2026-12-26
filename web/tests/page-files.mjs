// The files a page links beside it, through the development host: node tests/page-files.mjs
// [chromium|webkit]. The page (Sample.htm, at the workspace's root) links `pics/dot.png`, which the
// workspace has: the preview shows it, read through the host, and it is not reported missing.
// `missing.png`, which the workspace lacks, is still reported. `../dot.png` goes above the page's
// folder: it is never read, though the workspace's root has a `dot.png`, and stays reported. The
// page opened again reads its files again. A movie exported while the workspace still reads a file
// waits for it, and the person is told which files it was made without.
// Needs the engine and fonts built into public/ (pnpm run engine). Run it with no HTTP proxy set.
import { chromium, webkit } from '@playwright/test'
import { createServer } from 'vite'

const which = process.argv[2] === 'webkit' ? 'webkit' : 'chromium'
const server = await createServer({ configFile: new URL('../vite.config.ts', import.meta.url).pathname, server: { port: 0, host: '127.0.0.1' }, logLevel: 'error' })
await server.listen()
const browser = await (which === 'webkit' ? webkit : chromium).launch()
const page = await browser.newPage({ viewport: { width: 1280, height: 800 } })
page.setDefaultTimeout(15000)
const errors = []
page.on('pageerror', (error) => errors.push(error.message))
let failures = 0
const step = (name, ok, detail = '') => {
  if (!ok) failures += 1
  console.log(`${ok ? 'PASS' : 'FAIL'} ${which} ${name}${detail ? ` - ${detail}` : ''}`)
}
const until = async (check, tries = 100) => {
  for (let i = 0; i < tries; i += 1) {
    if (await check().catch(() => false)) return true
    await page.waitForTimeout(100)
  }
  return false
}
const kit = page.frameLocator('#kit')
const ready = async () => {
  await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes(' open in '), null, { timeout: 90000 })
  await kit.locator('[data-testid="html-source"]:not([disabled])').waitFor({ timeout: 60000 })
}
/** The colour of the picture both linked files hold: nothing else on the page uses it. */
const GREEN = [23, 211, 97]
const PAGE = '<!doctype html><html><head><title>Files</title><style>body{margin:0;display:flex}img{width:40px;height:40px;display:block}</style></head>'
  + '<body><img src="pics/dot.png"><img src="../dot.png"><img src="missing.png"></body></html>'
const diagnostics = () => kit.getByTestId('html-diagnostics').textContent().catch(() => '')
/** The page's pixel at (x, y), from the engine's picture of it at full size (the agent's preview). */
const pixelAt = (x, y) => page.evaluate(async ([x, y]) => {
  const png = (await window.devHost.connection().ai.preview(1_000_000)).png
  const image = new Image()
  image.src = `data:image/png;base64,${png}`
  await image.decode()
  const canvas = document.createElement('canvas')
  canvas.width = image.width
  canvas.height = image.height
  const context = canvas.getContext('2d')
  context.drawImage(image, 0, 0)
  return [...context.getImageData(x, y, 1, 1).data.slice(0, 3)]
}, [x, y])
const isGreen = (rgb) => rgb.every((value, index) => Math.abs(value - GREEN[index]) <= 2)
const shows = async () => {
  const text = await diagnostics()
  return text.includes('missing.png') && text.includes('https://kit.invalid/dot.png') && !text.includes('pics/dot.png') && isGreen(await pixelAt(20, 20))
}
try {
  // The notices the kit gives, and its reads of `pics/late.png`, held while `heldReads` is a list.
  await page.addInitScript(() => {
    window.kitNotices = []
    window.heldReads = null
    const post = MessagePort.prototype.postMessage
    MessagePort.prototype.postMessage = function (message, ...rest) {
      if (message?.method === 'host/notify') window.kitNotices.push(message.params)
      if (message?.method === 'host/read' && message.params?.path === 'pics/late.png' && window.heldReads) {
        window.heldReads.push(() => post.call(this, message, ...rest))
        return undefined
      }
      return post.call(this, message, ...rest)
    }
  })
  await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/dev.html?locale=en-US&modes=menus`)
  await ready()
  // Two files in one colour: one in a folder beside the page, one at the root (where `../` from the
  // page would land if the preview let it leave the page's folder).
  await page.evaluate(async (rgb) => {
    const canvas = document.createElement('canvas')
    canvas.width = 4
    canvas.height = 4
    const context = canvas.getContext('2d')
    context.fillStyle = `rgb(${rgb.join(',')})`
    context.fillRect(0, 0, 4, 4)
    const bytes = await (await new Promise((done) => canvas.toBlob(done, 'image/png'))).arrayBuffer()
    window.devHost.files.set('pics/dot.png', { bytes: bytes.slice(0), version: 1 })
    window.devHost.files.set('dot.png', { bytes: bytes.slice(0), version: 1 })
  }, GREEN)
  await page.evaluate((text) => window.devHost.connection().ai.run([{ command: 'file.setSource', params: { source: text } }], false), PAGE)
  step('the picture beside the page is shown and not reported missing', await until(shows), await diagnostics())
  step('a file the workspace lacks is still reported', (await diagnostics()).includes('`missing.png`'), await diagnostics())
  step('a path above the page\'s folder is refused: reported, not drawn', (await diagnostics()).includes('https://kit.invalid/dot.png') && !isGreen(await pixelAt(60, 20)),
    JSON.stringify(await pixelAt(60, 20)))
  // The page saves itself; opened again, its engine starts with no files and reads them again.
  await until(() => page.evaluate(() => window.devHost.changes.at(-1)?.dirty === false))
  await page.evaluate(() => window.devHost.reload())
  await ready()
  step('the page opened again reads its files again', await until(shows), await diagnostics())
  // A movie of a page whose picture the workspace is still reading.
  await kit.locator('body').evaluate(() => { window.heldReads = [] })
  await page.evaluate((text) => {
    window.devHost.files.set('pics/late.png', window.devHost.files.get('pics/dot.png'))
    return window.devHost.connection().ai.run([{ command: 'file.setSource', params: { source: text } }], false)
  }, PAGE.replace('pics/dot.png', 'pics/late.png'))
  const app = kit.locator('.kui-app').first()
  const mod = await app.evaluate(() => /Mac|iPhone|iPad/i.test(navigator.platform) ? 'Meta' : 'Control')
  await app.focus()
  await app.press(`${mod}+Shift+KeyE`)
  await kit.getByTestId('html-export-dialog').waitFor()
  for (const [field, value] of [['duration', '500'], ['fps', '2']]) {
    const input = kit.getByTestId(`html-export-dialog-field-${field}-input`)
    await input.fill(value)
    await input.press('Tab')
  }
  await kit.getByTestId('html-export-dialog-export').click()
  const written = () => page.evaluate(() => (window.devHost.files.get('Sample.mp4')?.bytes.byteLength ?? 0) > 64)
  const held = () => kit.locator('body').evaluate(() => window.heldReads.length)
  step('the page asks for its picture', await until(async () => (await held()) === 1))
  await page.waitForTimeout(1500)
  step('the movie waits for the picture', !(await written()))
  await kit.locator('body').evaluate(() => { for (const read of window.heldReads.splice(0)) read(); window.heldReads = null })
  step('and is written once the picture came', await until(written, 300))
  const told = () => kit.locator('body').evaluate(() => window.kitNotices.map((notice) => `${notice.level} ${notice.title}: ${notice.description}`).join(' | '))
  step('the person is told which files the movie was made without', await until(async () => {
    const text = await told()
    return text.includes('warning ') && text.includes('missing.png') && !text.includes('late.png')
  }), await told())
  step('no page errors', errors.length === 0, errors.join(' | '))
} catch (error) {
  failures += 1
  console.log(`FAIL ${which} ${error instanceof Error ? error.message.split('\n')[0] : String(error)}`)
} finally {
  await browser.close()
  await server.close()
}
process.exit(failures ? 1 : 0)

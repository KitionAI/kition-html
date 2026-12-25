// A page longer than its viewport, one that moves, and one in Chinese and Korean, in the preview
// through the development host: node tests/long-page.mjs [chromium|webkit].
// The preview opened on the first 640 x 480 pixels of a page and had nothing below; CSS animations
// and requestAnimationFrame's time stood still; East Asian text was boxes, since only Inter was
// loaded. The colours are read from the canvas the person sees.
// Needs the engine and fonts built into public/ (pnpm run engine). Run it with no HTTP proxy set.
import { readFileSync } from 'node:fs'
import { basename, extname } from 'node:path'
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
// The files the kit brings, by the names their files have in `resources/`: their content's.
const brought = new Map(JSON.parse(readFileSync(new URL('../../resources.lock.json', import.meta.url), 'utf8')).files.map((file) => [`${file.sha256}${extname(file.path)}`, basename(file.path)]))
const loaded = []
page.on('response', (response) => {
  const file = brought.get(basename(new URL(response.url()).pathname))
  if (file && response.ok()) loaded.push(file)
})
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
const panel = kit.getByTestId('html-preview-panel')
const surface = kit.getByTestId('kit-canvas-surface')
const picture = () => panel.getAttribute('data-picture')
const view = async () => {
  const [zoom, x, y] = ((await panel.getAttribute('data-view')) ?? '').split(' ').map(Number)
  return { zoom, x, y }
}
/** The colour the person sees at a point of the page (CSS pixels), from a picture of the preview. */
const seen = async (x, y) => {
  const [box, at] = [await surface.boundingBox(), await view()]
  const clip = { x: box.x + (x - at.x) * at.zoom, y: box.y + (y - at.y) * at.zoom, width: 2, height: 2 }
  const png = (await page.screenshot({ clip })).toString('base64')
  return page.evaluate(async (data) => {
    const image = new Image()
    image.src = `data:image/png;base64,${data}`
    await image.decode()
    const canvas = document.createElement('canvas')
    canvas.width = image.width
    canvas.height = image.height
    const context = canvas.getContext('2d')
    context.drawImage(image, 0, 0)
    return [...context.getImageData(0, 0, 1, 1).data.slice(0, 3)]
  }, png)
}
const near = (found, wanted, by = 40) => found.every((value, index) => Math.abs(value - wanted[index]) <= by)
const write = (source) => page.evaluate((text) => window.devHost.connection().ai.run([{ command: 'file.setSource', params: { source: text } }], false), source)
const ready = async () => {
  await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes(' open in '), null, { timeout: 90000 })
  await kit.locator('[data-testid="html-source"]:not([disabled])').waitFor({ timeout: 60000 })
}
const [WHITE, GREEN, RED, BLUE] = [[255, 255, 255], [0, 200, 0], [255, 0, 0], [0, 0, 255]]
const LONG = '<!doctype html><title>Long</title><style>body{margin:0;background:#fff}#top{height:40px;background:#f00}#rest{height:2420px}#end{height:40px;background:#00c800}</style><div id="top"></div><div id="rest"></div><div id="end"></div>'
const MOVES = '<!doctype html><title>Moves</title><style>body{margin:0;background:#fff}@keyframes turn{to{background:#00f}}#css{height:100px;background:#f00;animation:turn .4s linear forwards}#js{height:100px;width:0;background:#00c800}</style><div id="css"></div><div id="js"></div>'
  + '<script>const bar=document.getElementById("js");const step=time=>{bar.style.width=Math.min(300,time/2)+"px";if(time<900)requestAnimationFrame(step)};requestAnimationFrame(step)</script>'
const TEXT = '<!doctype html><title>Text</title><style>body{margin:20px;font:40px/60px Inter}</style><p>\u4e2d\u6587 \ud55c\uae00</p>'
try {
  await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/dev.html?locale=en-US&modes=menus`)
  await ready()
  await write(LONG)
  step('the preview is as long as the page', await until(async () => (await picture()) === '640 2500'), await picture())
  // The page saves itself; opened again, the preview opens at its top.
  await until(() => page.evaluate(() => window.devHost.changes.at(-1)?.dirty === false))
  await page.evaluate(() => window.devHost.reload())
  await ready()
  await until(async () => (await picture()) === '640 2500' && Number.isFinite((await view()).zoom))
  const box = await surface.boundingBox()
  const top = await view()
  step('a long page opens at its top, not fitted whole', await until(async () => near(await seen(320, 20), RED)) && top.y <= 0 && top.zoom > 0.6, JSON.stringify(top))
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2)
  for (let turn = 0; turn < 6; turn += 1) await page.mouse.wheel(0, 3000)
  const atEnd = async () => { const now = await view(); return now.y + box.height / now.zoom >= 2500 && near(await seen(320, 2480), GREEN) && near(await seen(320, 2440), WHITE) }
  step('it scrolls to its end', await until(atEnd), JSON.stringify(await view()))

  await write(MOVES)
  step('a CSS animation runs to its end', await until(async () => near(await seen(320, 50), BLUE)), JSON.stringify(await seen(320, 50)))
  step('an animation that counts time moves', await until(async () => near(await seen(280, 150), GREEN)), JSON.stringify(await seen(280, 150)))

  step('no East Asian face is loaded before a page needs it', !loaded.some((file) => /Droid|Nanum/.test(file)), loaded.join(' '))
  await write(TEXT)
  const faces = () => ['DroidSansFallbackFull.ttf', 'NanumGothic-Regular.ttf'].every((file) => loaded.includes(file))
  step('Chinese and Korean text loads the faces', await until(async () => faces()), loaded.join(' '))
  step('no page errors', errors.length === 0, errors.join(' | '))
} catch (error) {
  failures += 1
  console.log(`FAIL ${which} ${error instanceof Error ? error.message.split('\n')[0] : String(error)}`)
} finally {
  await browser.close()
  await server.close()
}
process.exit(failures ? 1 : 0)

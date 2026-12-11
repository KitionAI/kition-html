// The person's view of a page (capability `view-state`; H5), through the
// development host: node tests/view-state.mjs [chromium|webkit]. The preview zoomed in and scrolled,
// the host keeps { v: 1, page, camera } once the view rests, without touching the file; the page
// saves with it kept; the page opened again shows the camera the person left.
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
const FILE = 'Sample.htm'
const ready = async () => {
  await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes(' open in '), null, { timeout: 90000 })
  await kit.locator('[data-testid="html-source"]:not([disabled])').waitFor({ timeout: 60000 })
}
const viewOf = async () => (await kit.getByTestId('html-preview-panel').getAttribute('data-view'))?.split(' ').map(Number) ?? []
const kept = () => page.evaluate((path) => window.devHost.history.viewState(path)?.state ?? null, FILE)
const near = (a, b, by = 1) => Math.abs(a - b) <= by
try {
  await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/dev.html?locale=en-US&modes=menus&view-state=1`)
  await ready()
  step('the preview has a view', await until(async () => (await viewOf()).length === 3))
  const fileBefore = await page.evaluate((path) => window.devHost.files.get(path)?.version, FILE)
  // Zoom in with the keyboard on the preview, scroll down, and let the view rest.
  await kit.getByTestId('html-preview').click({ position: { x: 20, y: 20 } })
  const mod = (await page.evaluate(() => /Mac|iPhone|iPad/i.test(navigator.platform))) ? 'Meta' : 'Control'
  await page.keyboard.press(`${mod}+Equal`)
  await page.keyboard.press(`${mod}+Equal`)
  const box = await kit.getByTestId('html-preview').boundingBox()
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2)
  await page.mouse.wheel(0, 120)
  await page.waitForTimeout(300)
  const [zoom, x, y] = await viewOf()
  step('the view moved', zoom > 1.2, JSON.stringify([zoom, x, y]))
  step('the host keeps the page and the camera once the view rests', await until(async () => {
    const state = await kept()
    return state?.v === 1 && state.page === 'page' && near(state.camera?.zoom, zoom, 1e-6) && near(state.camera?.x, x) && near(state.camera?.y, y)
  }, 60), JSON.stringify(await kept()))
  step('the file is not changed by the view', (await page.evaluate((path) => window.devHost.files.get(path)?.version, FILE)) === fileBefore)
  await page.evaluate(() => window.devHost.reload())
  await ready()
  step('opened again with the camera they left', await until(async () => {
    const [z2, x2, y2] = await viewOf()
    return near(z2, zoom, 1e-6) && near(x2, x) && near(y2, y)
  }, 100), JSON.stringify({ now: await viewOf(), was: [zoom, x, y] }))
  // An edit saves itself (autosave) with the view kept beside it.
  await page.evaluate(() => window.devHost.connection().ai.run([{ command: 'comment.add', params: { anchor: { page: 'page', point: { x: 10, y: 10 } }, body: 'Here' } }], false))
  step('the page saves with its view kept', await until(async () => (await kept())?.camera !== undefined && page.evaluate(() => window.devHost.changes.at(-1)?.dirty === false)))
  step('no page errors', errors.length === 0, errors.join(' | '))
} catch (error) {
  failures += 1
  console.log(`FAIL ${which} ${error instanceof Error ? error.message.split('\n')[0] : String(error)}`)
} finally {
  await browser.close()
  await server.close()
}
process.exit(failures ? 1 : 0)

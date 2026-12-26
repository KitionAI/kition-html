// The editor's limits are the kit's, through the development host: node tests/limits.mjs
// [chromium|webkit]. The source panel cut text put in at 1 MiB, though the kit takes a page of
// 8 MiB; and the export dialog offered a minute for every page, though a movie of a long page holds
// less, which the export said only after it was started.
// Needs the engine and fonts built into public/ (pnpm run engine). Run it with no HTTP proxy set.
import { chromium, webkit } from '@playwright/test'
import { createServer } from 'vite'

const which = process.argv[2] === 'webkit' ? 'webkit' : 'chromium'
const server = await createServer({ configFile: new URL('../vite.config.ts', import.meta.url).pathname, server: { port: 0, host: '127.0.0.1' }, logLevel: 'error' })
await server.listen()
const browser = await (which === 'webkit' ? webkit : chromium).launch()
const page = await browser.newPage({ viewport: { width: 1280, height: 800 } })
page.setDefaultTimeout(30000)
const errors = []
page.on('pageerror', (error) => errors.push(error.message))
let failures = 0
const step = (name, ok, detail = '') => {
  if (!ok) failures += 1
  console.log(`${ok ? 'PASS' : 'FAIL'} ${which} ${name}${detail ? ` - ${detail}` : ''}`)
}
const until = async (check, tries = 300) => {
  for (let i = 0; i < tries; i += 1) {
    if (await check().catch(() => false)) return true
    await page.waitForTimeout(100)
  }
  return false
}
const kit = page.frameLocator('#kit')
const source = kit.getByTestId('html-source')
const panel = kit.getByTestId('html-preview-panel')
const dialog = kit.getByTestId('html-export-dialog')
const field = (name) => kit.getByTestId(`html-export-dialog-field-${name}-input`)
const write = (text) => page.evaluate((next) => window.devHost.connection().ai.run([{ command: 'file.setSource', params: { source: next } }], false), text)
const saved = () => page.evaluate(() => new TextDecoder().decode([...window.devHost.files.values()][0]?.bytes ?? new Uint8Array()))
const tall = (height) => `<!doctype html><title>Tall</title><style>body{margin:0}div{height:${height}px}</style><div></div>`
const openExport = async () => {
  const app = kit.locator('.kui-app').first()
  const mod = await app.evaluate(() => /Mac|iPhone|iPad/i.test(navigator.platform) ? 'Meta' : 'Control')
  await app.focus()
  await app.press(`${mod}+Shift+KeyE`)
  await dialog.waitFor()
}
const fill = async (name, value) => {
  await field(name).fill(value)
  await field(name).press('Tab')
  return field(name).inputValue()
}
try {
  await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/dev.html?locale=en-US&modes=menus`)
  await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes(' open in '), null, { timeout: 90000 })
  await kit.locator('[data-testid="html-source"]:not([disabled])').waitFor({ timeout: 60000 })

  // A page of one viewport: a minute, as the command says.
  await write(tall(100))
  await until(async () => (await panel.getAttribute('data-picture')) === '640 480')
  await openExport()
  step('a short page may have a movie of a minute', await fill('duration', '60000') === '60000' && !/Duration, at most/.test(await dialog.innerText()), await dialog.innerText())
  await kit.getByTestId('html-export-dialog-cancel').click()
  await dialog.waitFor({ state: 'detached' })

  // A longer one has a shorter movie, said before the export starts.
  await write(tall(9000))
  await until(async () => (await panel.getAttribute('data-picture')) === '640 9000')
  const offered = await until(async () => {
    await openExport()
    if (/Duration, at most 13541 ms/.test(await dialog.innerText())) return true
    await kit.getByTestId('html-export-dialog-cancel').click()
    await dialog.waitFor({ state: 'detached' })
    return false
  }, 20)
  step('a long page says the longest movie it may have', offered, offered ? '' : 'never said')
  step('a longer one becomes the longest', await fill('duration', '60000') === '13541', await field('duration').inputValue())
  step('and the frame rate says what it leaves room for', /Fps, at most 24/.test(await dialog.innerText()), await dialog.innerText())
  step('a shorter one leaves room for the fastest', await fill('duration', '3000') === '3000' && await fill('fps', '60') === '60' && /Duration, at most 5416 ms/.test(await dialog.innerText()), await dialog.innerText())
  await kit.getByTestId('html-export-dialog-cancel').click()
  await dialog.waitFor({ state: 'detached' })

  // Text put into the source panel stays whole over the panel's old limit, 1 MiB.
  const line = `${'0123456789'.repeat(100)}\n`
  const big = `<!doctype html><title>Big</title><p>Shown</p>\n<!--\n${line.repeat(1100)}-->\n<p>The end</p>\n`
  await source.focus()
  await source.evaluate((area) => area.select())
  await page.keyboard.insertText(big)
  step('the source panel takes more than 1 MiB', big.length > 1024 * 1024 && (await source.inputValue()) === big, `${(await source.inputValue()).length} of ${big.length}`)
  step('and the page saved is all of it', await until(async () => (await saved()) === big), `${(await saved()).length} of ${big.length}`)
  step('no page errors', errors.length === 0, errors.join(' | '))
} catch (error) {
  failures += 1
  console.log(`FAIL ${which} ${error instanceof Error ? error.message.split('\n')[0] : String(error)}`)
} finally {
  await browser.close()
  await server.close()
}
process.exit(failures ? 1 : 0)

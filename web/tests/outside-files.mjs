// A page's file as another program left it while the page was closed, through the development host
// with the KDM state store on: node tests/outside-files.mjs [chromium|webkit]. A file it emptied
// opens empty, not with the text the stored KDM state still has. A page with a form feed opens and
// can be typed in. A page that is not UTF-8 opens read-only, says so, and keeps its bytes.
// Needs the engine and fonts built into public/ (pnpm run engine). Run it with no HTTP proxy set.
import { chromium, webkit } from '@playwright/test'
import { createServer } from 'vite'

const which = process.argv[2] === 'webkit' ? 'webkit' : 'chromium'
const FILE = 'Sample.htm'
/** A page saved in GB18030. */
const NOT_UTF8 = [...new TextEncoder().encode('<p>'), 0xc4, 0xe3, 0xba, 0xc3, ...new TextEncoder().encode(', world</p>\n')]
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
const source = kit.getByTestId('html-source')
const fileBytes = () => page.evaluate((path) => [...new Uint8Array(window.devHost.files.get(path).bytes)], FILE)
const encoded = (text) => [...new TextEncoder().encode(text)]
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b)
/** Another program writes `bytes` to the closed file, and it is opened again. */
const reopenedWith = async (bytes) => {
  await (await (await page.$('#kit')).contentFrame()).evaluate(() => { window.beforeReopen = true })
  await page.evaluate((bytes) => window.devHost.reopenChanged(new Uint8Array(bytes).buffer), bytes)
  await (await (await page.$('#kit')).contentFrame()).waitForFunction(() => window.beforeReopen === undefined, null, { timeout: 60000 })
  await kit.locator('[data-testid="html-source"]:not([disabled])').waitFor({ timeout: 60000 })
}
try {
  await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/dev.html?locale=en-US&kdm-state=1`)
  await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes(' open in '), null, { timeout: 90000 })
  await kit.locator('[data-testid="html-source"]:not([disabled])').waitFor({ timeout: 60000 })

  const typed = '<p>Before</p>'
  await source.fill(typed)
  step('the page is saved', await until(async () => same(await fileBytes(), encoded(typed))), JSON.stringify(await fileBytes()))
  step('its KDM state is kept', await until(() => page.evaluate((path) => window.devHost.history.kdmState(path) != null, FILE)))

  await reopenedWith([])
  step('a page emptied while it was closed opens empty', (await source.inputValue()) === '', JSON.stringify(await source.inputValue()))
  step('with no message', (await kit.getByTestId('html-not-utf8').count()) === 0)

  const formFeed = '<p>one\ftwo</p>'
  await reopenedWith(encoded(formFeed))
  step('a page with a form feed opens', (await source.inputValue()) === formFeed, JSON.stringify(await source.inputValue()))
  await source.focus()
  await source.evaluate((field) => field.setSelectionRange(field.value.length, field.value.length))
  await page.keyboard.type('<p>three</p>', { delay: 20 })
  step('and can be typed in', await until(async () => same(await fileBytes(), encoded(`${formFeed}<p>three</p>`))), JSON.stringify(await fileBytes()))

  await reopenedWith(NOT_UTF8)
  step('a file that is not UTF-8 opens and shows what can be read', await until(async () => (await source.inputValue()).includes(', world</p>')), JSON.stringify(await source.inputValue()))
  step('it says it is read-only', (await kit.getByTestId('html-not-utf8').innerText()).includes('not valid UTF-8'))
  step('its source cannot be typed in', await source.evaluate((field) => field.readOnly))
  await page.waitForTimeout(1500)
  step('and its bytes stay', same(await fileBytes(), NOT_UTF8), JSON.stringify(await fileBytes()))
  step('no page errors', errors.length === 0, errors.join(' | '))
} catch (error) {
  failures += 1
  console.log(`FAIL ${which} ${error instanceof Error ? error.message.split('\n')[0] : String(error)}`)
} finally {
  await browser.close()
  await server.close()
}
process.exit(failures ? 1 : 0)

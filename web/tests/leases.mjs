// The page's leases while others edit it (web/src/leases.ts), through the development host with
// ordered editing and leases: node tests/leases.mjs [chromium|webkit].
// - Every command that writes has a plan; one with none is refused (L4), and an agent's takes the
//   whole document (checked on the plan itself).
// - Replace HTML… holds the page lease while its dialog is open; Apply confirms it first (L2): when
//   another editor holds it now, or it expired and the host cannot be reached, nothing is written,
//   the dialog closes and the person is told why; still held, the page is replaced.
// Run it with no HTTP proxy set.
import assert from 'node:assert/strict'
import { chromium, webkit } from '@playwright/test'
import { createServer } from 'vite'
import { planLease } from '../src/leases.ts'

const which = process.argv[2] === 'webkit' ? 'webkit' : 'chromium'
let failures = 0
const step = (name, ok, detail = '') => {
  if (!ok) failures += 1
  console.log(`${ok ? 'PASS' : 'FAIL'} ${which} ${name}${detail ? ` - ${detail}` : ''}`)
}

// L4: the plans. A command that reads takes nothing, a whole page takes `page`, text edits nothing,
// and a command that writes with no plan has none (null), whatever its name.
const writes = (id) => ({ 'file.setSource': true, 'edit.replace': true, 'future.write': true, 'future.read': false })[id]
step('Replace HTML takes the page', planLease('file.setSource', {}, writes)?.scope === 'page')
step('text edits, undo and redo take no lease', ['edit.replace', 'edit.undo', 'edit.redo'].every((id) => planLease(id, {}, writes)?.scope === null))
step('a command that reads takes no lease', planLease('future.read', {}, writes)?.scope === null && planLease('file.render', {}, () => undefined)?.scope === null)
step('a command that writes with no plan has none', planLease('future.write', {}, writes) === null && planLease('future.unknown', {}, writes) === null)

const server = await createServer({ configFile: new URL('../vite.config.ts', import.meta.url).pathname, server: { port: 0, host: '127.0.0.1' }, logLevel: 'error' })
await server.listen()
const browser = await (which === 'webkit' ? webkit : chromium).launch()
const page = await browser.newPage({ viewport: { width: 1280, height: 800 } })
page.setDefaultTimeout(15000)
const errors = []
page.on('pageerror', (error) => errors.push(error.message))
const kit = page.frameLocator('#kit')
const field = kit.getByTestId('html-source')
const until = async (check, tries = 100) => {
  for (let i = 0; i < tries; i += 1) {
    if (await check().catch(() => false)) return true
    await page.waitForTimeout(100)
  }
  return false
}
const ada = { principal: 'ada', name: 'Ada', color: '#2563eb', selection: [] }
const held = { scope: 'page', holder: { principalId: 'ada', name: 'Ada', color: ada.color, self: false } }

try {
  await page.addInitScript(() => {
    window.localStorage.setItem('kit.html.autosave', 'off')
    window.leaseNotices = []
    const post = MessagePort.prototype.postMessage
    MessagePort.prototype.postMessage = function (message, ...rest) {
      if (message?.method === 'host/notify') window.leaseNotices.push(message.params)
      // The host cannot be reached: every lease request fails as a lost connection does.
      if (message?.method === 'host/leaseAcquire' && window.htmlOffline) message = { ...message, method: 'host/leaseAcquireOffline' }
      return post.call(this, message, ...rest)
    }
  })
  await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/dev.html?modes=menus&locale=en-US&kdm-state=1&live=1&presence=1&leases=1`)
  await kit.locator('[data-testid="html-source"]:not([disabled])').waitFor({ timeout: 45000 })
  const original = await field.inputValue()
  const notices = () => kit.locator('body').evaluate(() => window.leaseNotices.splice(0))
  // What the kit hears as the document's leases (the host's own list is unchanged).
  const heard = (leases) => page.evaluate((leases) => window.devHost.connection().leasesChanged(leases), leases)
  const engineSource = () => page.evaluate(async () => {
    const answer = await window.devHost.connection().ai.inspect({ origin: 'system' })
    return String((answer.details ?? answer).source ?? '')
  })
  /** Opens Replace HTML…, lets `meanwhile` happen while the dialog holds the lease, then applies `text`. */
  const replace = async (text, meanwhile) => {
    await kit.locator('.kui-frame-top [data-kit-ui-id="menu:Edit"]').first().click()
    await kit.getByText('Replace HTML…', { exact: true }).filter({ visible: true }).first().click()
    const dialog = kit.getByRole('dialog')
    await dialog.waitFor()
    await meanwhile()
    await dialog.locator('textarea').fill(text)
    await kit.getByTestId('command-dialog-run').click()
    await dialog.waitFor({ state: 'detached' })
  }
  await notices()

  // Ada holds the page now (the kit hears it): nothing is written, the person is told who.
  await replace('<p>Ada holds it</p>', async () => {
    await page.evaluate(([peer, lease]) => window.devHost.setPeers([peer], [lease]), [ada, held])
    await heard([held])
  })
  let told = []
  step('taken by Ada: the person is told', await until(async () => (told = [...told, ...(await notices())]).some((notice) => notice.title === 'Ada is editing this page')), JSON.stringify(told))
  step('taken by Ada: nothing is written', (await engineSource()) === original && (await field.inputValue()) === original)
  await page.evaluate(() => window.devHost.setPeers([], []))
  await heard([])

  // The lease expired (the kit's list no longer has it) and the host cannot be reached.
  await replace('<p>offline</p>', async () => {
    await heard([])
    await kit.locator('body').evaluate(() => { window.htmlOffline = true })
  })
  told = []
  step('expired and offline: the person is told', await until(async () => (told = [...told, ...(await notices())]).some((notice) => /cannot be reached/.test(notice.title))), JSON.stringify(told))
  step('expired and offline: nothing is written', (await engineSource()) === original)
  await kit.locator('body').evaluate(() => { window.htmlOffline = false })

  // Still held at Apply: the page is replaced.
  await replace('<p>Replaced</p>', async () => {})
  step('still held: the page is replaced', await until(async () => (await engineSource()) === '<p>Replaced</p>'))
  step('no page errors', errors.length === 0, errors.join(' | '))
} catch (error) {
  failures += 1
  console.log(`FAIL ${which} ${error instanceof Error ? error.message.split('\n')[0] : String(error)}`)
} finally {
  await browser.close()
  await server.close()
}
process.exit(failures ? 1 : 0)

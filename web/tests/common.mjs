// KitCommon 1.0 in the HTML editor, on its sample through the development host:
// node tests/common.mjs [chromium|webkit]. First kition-base's shared editor test
// (`checkCommonEditor`, `@kition/base/dev-host/common-smoke`): the status bar, the export dialog,
// the File menu's rows in their order, the command palette, the find bar
// on Mod+F and the zoom control. Then the kit's own: the Edit menu holds Replace HTML…, Find… and
// Replace…; File ▸ Properties… shows the page's facts; Mod+F from the source finds in it and
// selects the match there, Enter goes to the next; Replace replaces the match shown in the source.
// Last, the panes: no heading row (each pane is named by its aria-label), and the diagnostics bar
// only while the page has diagnostics, however soon after the find bar closed the source is typed.
// Prints PASS or FAIL per step. Needs the engine and fonts built into public/ (pnpm run engine).
// Run it with no HTTP proxy set: the dev server is on loopback.
import { readFileSync } from 'node:fs'
import { chromium, webkit } from '@playwright/test'
import { createServer } from 'vite'
import { checkCommonEditor } from '@kition/base/dev-host/common-smoke'

const manifest = JSON.parse(readFileSync(new URL('../../kit.json', import.meta.url), 'utf8'))
const which = process.argv[2] === 'webkit' ? 'webkit' : 'chromium'
const server = await createServer({ configFile: new URL('../vite.config.ts', import.meta.url).pathname, server: { port: 0, host: '127.0.0.1' }, logLevel: 'error' })
await server.listen()
const origin = `http://127.0.0.1:${server.httpServer.address().port}`
const browser = await (which === 'webkit' ? webkit : chromium).launch()
let failures = 0
const step = (name, ok, detail = '') => {
  if (!ok) failures += 1
  console.log(`${ok ? 'PASS' : 'FAIL'} ${manifest.id} ${name}${detail ? ` - ${detail}` : ''}`)
}
try {
  const page = await (await browser.newContext({ viewport: { width: 1280, height: 900 } })).newPage()
  page.setDefaultTimeout(10000)
  const errors = []
  page.on('pageerror', (error) => errors.push(error.message))
  await page.goto(`${origin}/dev.html?modes=menus&locale=en-US`)
  const kit = await (await page.waitForSelector('#kit')).contentFrame()
  const source = kit.getByTestId('html-source')
  // The page is open and its commands are in: the source holds the sample.
  await kit.waitForFunction(() => (document.querySelector('[data-testid="html-source"]')?.value ?? '').includes('Spring concert'), null, { timeout: 30000 })
  const results = await checkCommonEditor(kit, { exports: manifest.exports?.length ?? 0, find: true, zoom: true })
  for (const result of results) step(result.step, result.ok, result.detail)

  const mod = (await kit.evaluate(() => /Mac|iPhone|iPad/i.test(navigator.platform))) ? 'Meta' : 'Control'
  const menuRows = async () => (await kit.locator('.kui-popover [role="menuitem"]').allTextContents()).map((text) => text.replace(/(Cmd|Ctrl|⌘|⇧|⌥).*$/, '').trim())

  // The Edit menu: replacing the source, then Find… and Replace… under their shared labels.
  await kit.locator('.kui-frame-top [data-kit-ui-id="menu:Edit"]').first().click()
  const edit = await menuRows()
  step('edit-menu', ['Replace HTML…', 'Find…', 'Replace…'].every((label) => edit.some((row) => row.startsWith(label))), edit.join(', '))
  await kit.locator('.kui-app').first().press('Escape')

  // File ▸ Properties…: the page's facts, read from file.properties.
  await kit.locator('.kui-frame-top [data-kit-ui-id="menu:File"]').first().click()
  await kit.locator('.kui-popover [role="menuitem"]', { hasText: 'Properties…' }).first().click()
  const fact = kit.getByTestId('html-properties-fact-0')
  const facts = await fact.waitFor({ state: 'visible' }).then(() => fact.textContent(), () => '')
  step('properties', /Bytes/.test(facts ?? ''), `the first fact: ${facts}`)
  await kit.getByTestId('html-properties-close').click().catch(() => undefined)

  // Find from the source: Mod+F opens the bar, the query is found in the source and selected there.
  const selection = () => source.evaluate((field) => [field.selectionStart, field.selectionEnd, field.value.slice(field.selectionStart, field.selectionEnd)])
  await source.click()
  await source.press(`${mod}+KeyF`)
  const field = kit.getByTestId('html-find-bar-input')
  await field.waitFor({ state: 'visible' })
  await field.fill('card')
  const selectedOnce = await kit.waitForFunction(() => {
    const area = document.querySelector('[data-testid="html-source"]')
    return area && area.value.slice(area.selectionStart, area.selectionEnd) === 'card'
  }, null, { timeout: 5000 }).then(() => true, () => false)
  const [first] = await selection()
  step('find-selects', selectedOnce, `the source's selection: ${JSON.stringify(await selection())}`)
  const highlight = kit.locator('.html-source-box mark')
  // The find field keeps the keyboard while the current selection is painted inside the source.
  const showsMatch = () => highlight.evaluate((mark) => {
    const area = document.getElementById('html-source')
    const prefix = document.createRange()
    prefix.setStart(mark.parentElement, 0)
    prefix.setEndBefore(mark)
    const hit = mark.getBoundingClientRect()
    const box = area.getBoundingClientRect()
    return document.activeElement?.dataset.testid === 'html-find-bar-input'
      && prefix.toString().length === area.selectionStart
      && mark.textContent === area.value.slice(area.selectionStart, area.selectionEnd)
      && getComputedStyle(mark).backgroundColor !== 'rgba(0, 0, 0, 0)'
      && hit.width > 0 && hit.height > 0 && hit.top >= box.top && hit.bottom <= box.bottom
  })
  step('find-highlights', await highlight.isVisible() && await showsMatch())
  await field.press('Enter')
  const moved = await kit.waitForFunction((before) => {
    const area = document.querySelector('[data-testid="html-source"]')
    return area && area.selectionStart !== before && area.value.slice(area.selectionStart, area.selectionEnd) === 'card'
  }, first, { timeout: 5000 }).then(() => true, () => false)
  step('find-next', moved, `the source's selection: ${JSON.stringify(await selection())}`)

  step('find-next-highlights', await highlight.isVisible() && await showsMatch())

  // Replace: Mod+Alt+F opens the Replace row; Replace replaces the match shown.
  await field.press(`${mod}+Alt+KeyF`)
  const replacement = kit.getByTestId('html-find-bar-replace-input')
  const replaceRow = await replacement.waitFor({ state: 'visible', timeout: 3000 }).then(() => true, () => false)
  step('replace-key', replaceRow, 'Mod+Alt+F opens the Replace row')
  if (replaceRow) {
    await replacement.fill('panel')
    await kit.getByTestId('html-find-bar-replace').click()
    const replaced = await kit.waitForFunction(() => (document.querySelector('[data-testid="html-source"]')?.value ?? '').includes('class="panel"'), null, { timeout: 5000 }).then(() => true, () => false)
    step('replace', replaced, 'the shown match became "panel" in the source')
  }
  await kit.getByTestId('html-find-bar-close').click().catch(() => undefined)

  step('find-close', await highlight.isHidden() && await source.evaluate((area) => area === document.activeElement))

  // A match at the far end of one wrapped source line is scrolled into view.
  await source.fill('<p>' + 'wrapped '.repeat(800) + 'needle</p>')
  await source.press(`${mod}+KeyF`)
  await field.fill('needle')
  await highlight.filter({ hasText: 'needle' }).waitFor({ state: 'visible' })
  step('find-wrapped', await source.evaluate((area) => area.scrollTop > 0) && await showsMatch())

  // Reopening with no selection keeps the query. Its old match was cleared on close.
  await field.press('Escape')
  await field.waitFor({ state: 'hidden' })
  await source.press('ArrowRight')
  await source.press(`${mod}+KeyF`)
  await field.waitFor({ state: 'visible' })
  step('find-reopen', await field.inputValue() === 'needle' && await highlight.isHidden())
  await field.press('Enter')
  await highlight.filter({ hasText: 'needle' }).waitFor({ state: 'visible' })
  await field.fill('')
  await highlight.waitFor({ state: 'hidden' })
  step('find-clear', await field.evaluate((input) => input === document.activeElement))
  await kit.getByTestId('html-find-bar-close').click().catch(() => undefined)

  // The panes carry no heading row: each is named by its aria-label, and its content starts at its
  // top. With no diagnostics there is no diagnostics bar, and the preview fills its pane's height.
  const diagnostics = kit.getByTestId('html-diagnostics')
  const sourcePane = kit.getByRole('region', { name: 'HTML source' })
  const previewPane = kit.getByRole('region', { name: 'Preview' })
  const preview = previewPane.getByTestId('kit-canvas')
  /** Pixels between two boxes' edges: [top, bottom]. */
  const gaps = async (outer, inner) => {
    const [a, b] = [await outer.boundingBox(), await inner.boundingBox()]
    return a && b ? [b.y - a.y, a.y + a.height - (b.y + b.height)] : [Infinity, Infinity]
  }
  // What the source field and the engine's worker do from here, for a step that fails: whether the text
  // typed got into the field, was sent, and was answered.
  await source.evaluate((area) => {
    const start = performance.now()
    window.sourceLog = []
    const note = (what) => {
      window.sourceLog.push(`${Math.round(performance.now() - start)} ${what}`)
      if (window.sourceLog.length > 60) window.sourceLog.shift()
    }
    const holds = () => `${area.value.length} characters, ${/missing-picture/.test(area.value) ? 'a picture missing' : 'nothing missing'}`
    area.addEventListener('input', () => note(`typed: ${holds()}`))
    for (const type of ['focus', 'blur']) area.addEventListener(type, () => note(`${type}: ${holds()}`))
    new MutationObserver(() => note(area.disabled ? 'disabled' : 'enabled')).observe(area, { attributes: true, attributeFilter: ['disabled'] })
    const send = Worker.prototype.postMessage
    const listening = new WeakSet()
    const asked = new Map()
    Worker.prototype.postMessage = function (message, ...rest) {
      if (!listening.has(this)) {
        listening.add(this)
        this.addEventListener('message', ({ data }) => {
          if (asked.has(data?.id)) note(`answered ${data.id}: ${data.ok ? 'done' : JSON.stringify(data.error ?? data).slice(0, 200)}`)
          asked.delete(data?.id)
        })
      }
      const { id, request } = message ?? {}
      const what = request?.command === 'file.setSource' ? `file.setSource ${request.params.source.length} on ${request.params.base?.length}` : request?.method === 'check' ? 'check' : null
      if (what) {
        asked.set(id, what)
        note(`sent ${id}: ${what}`)
      }
      return send.call(this, message, ...rest)
    }
  })
  const happened = () => source.evaluate((area) => [...window.sourceLog, `now: ${area.value.length} characters, focus in ${document.activeElement?.id || document.activeElement?.tagName}`].join(' | '))

  await source.fill('<!doctype html><p>A page with nothing missing.</p>')
  const clean = await diagnostics.waitFor({ state: 'detached', timeout: 10000 }).then(() => true, () => false)
  const labelled = await sourcePane.getByRole('textbox', { name: 'HTML source', exact: true }).evaluate((area) => area.dataset.testid === 'html-source')
  const sourceGaps = await gaps(sourcePane, kit.getByTestId('html-source'))
  const previewGaps = await gaps(previewPane, preview)
  const headings = await kit.locator('.html-editor').getByText(/^(HTML source|Preview|Source)$/).filter({ visible: true }).count()
  step('panes-no-headings', labelled && headings === 0 && sourceGaps[0] < 1 && previewGaps[0] < 1,
    `textarea labelled ${labelled}, visible headings ${headings}, source top gap ${sourceGaps[0]}, preview top gap ${previewGaps[0]}`)
  step('diagnostics-none', clean && previewGaps[1] < 1, `bar gone ${clean}, preview bottom gap ${previewGaps[1]}`)

  // One diagnostic: a picture the kit cannot load. The bar appears under the preview and names it.
  await source.fill('<!doctype html><p>A page with <img src="images/missing-picture.jpg" alt="missing"></p>')
  const named = await diagnostics.waitFor({ state: 'visible', timeout: 10000 })
    .then(() => kit.waitForFunction(() => /html\.resource-unavailable.*missing-picture\.jpg/.test(document.querySelector('[data-testid="html-diagnostics"]')?.textContent ?? ''), null, { timeout: 10000 }))
    .then(() => true, () => false)
  step('diagnostics-shown', named && await previewPane.locator('[data-testid="html-diagnostics"]').count() === 1, named ? `the bar: ${await diagnostics.textContent().catch(() => '(none)')}` : `the bar: (none); ${await happened()}`)

  // Fixed: the picture is gone, and so is the bar.
  await source.fill('<!doctype html><p>A page with nothing missing.</p>')
  const cleared = await diagnostics.waitFor({ state: 'detached', timeout: 10000 }).then(() => true, () => false)
  step('diagnostics-cleared', cleared && (await gaps(previewPane, preview))[1] < 1)

  // The bar follows the source each time: two texts one right after the other, the find bar just closed.
  // Each round misses a picture of its own, so that a bar left from the round before does not pass for it.
  const rounds = 10
  let followed = 0
  while (followed < rounds) {
    await source.press(`${mod}+KeyF`)
    await field.fill('nothing')
    await kit.getByTestId('html-find-bar-close').click()
    await source.fill('<!doctype html><p>A page with nothing missing.</p>')
    if (!await diagnostics.waitFor({ state: 'detached', timeout: 10000 }).then(() => true, () => false)) break
    const picture = `missing-picture-${followed + 1}.jpg`
    await source.fill(`<!doctype html><p>A page with <img src="images/${picture}" alt="missing"></p>`)
    const told = await kit.waitForFunction((name) => {
      const lines = document.querySelector('[data-testid="html-diagnostics"]')?.textContent ?? ''
      return lines.includes('html.resource-unavailable') && lines.includes(name) && lines.split('missing-picture').length === lines.split(name).length
    }, picture, { timeout: 10000 }).then(() => true, () => false)
    if (!told) break
    followed += 1
  }
  step('diagnostics-follow', followed === rounds, followed === rounds ? `${rounds} times` : `not the ${followed + 1}. time; ${await happened()}`)

  step('no page errors', errors.length === 0, errors.join(' | '))
} finally {
  await browser.close()
  await server.close()
}
console.log(`${which}: ${failures ? `${failures} failed` : 'all passed'}`)
process.exit(failures ? 1 : 0)

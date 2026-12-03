// A viewer's screen (the page opened read-only, Kit UI mode `view`, through the development host's
// `?role=viewer`): nothing on it invites editing, and nothing a person does writes.
//   open    nothing pops up on opening, and clicking the preview (its scripts react) writes nothing
//   source  the source is text to read, select and copy: no caret, no field's focus ring; typing,
//           Enter, Backspace, Delete, Mod+X and Mod+V change nothing, and Mod+C copies
//   menus   no Edit menu (Replace HTML…, Undo, Redo, Replace…); Mod+F still finds in the source,
//           Mod+Alt+F opens no Replace row, and no Replace HTML dialog opens
// node tests/viewer.mjs [chromium|webkit] [open|source|menus …]: every segment without one.
// Prints PASS or FAIL per step. Needs the engine and fonts built into public/ (pnpm run engine).
// Run it with no HTTP proxy set: the dev server is on loopback.
import { readFileSync } from 'node:fs'
import { chromium, webkit } from '@playwright/test'
import { createServer } from 'vite'

const manifest = JSON.parse(readFileSync(new URL('../../kit.json', import.meta.url), 'utf8'))
const which = process.argv[2] === 'webkit' ? 'webkit' : 'chromium'
const SEGMENTS = ['open', 'source', 'menus']
const asked = process.argv.slice(3)
const unknown = asked.filter((name) => !SEGMENTS.includes(name))
if (unknown.length) {
  console.error(`unknown segment: ${unknown.join(', ')} (have ${SEGMENTS.join(', ')})`)
  process.exit(2)
}
const chosen = asked.length ? asked : SEGMENTS
const server = await createServer({ configFile: new URL('../vite.config.ts', import.meta.url).pathname, server: { port: 0, host: '127.0.0.1' }, logLevel: 'error' })
await server.listen()
const origin = `http://127.0.0.1:${server.httpServer.address().port}`
const browser = await (which === 'webkit' ? webkit : chromium).launch()
let failures = 0
const step = (name, ok, detail = '') => {
  if (!ok) failures += 1
  console.log(`${ok ? 'PASS' : 'FAIL'} ${manifest.id} viewer ${name}${detail ? ` - ${detail}` : ''}`)
}
const wait = (ms) => new Promise((done) => setTimeout(done, ms))

/** Opens the sample read-only, as a viewer, and waits until its source is shown. */
async function openViewer() {
  const page = await (await browser.newContext({ viewport: { width: 1280, height: 900 } })).newPage()
  page.setDefaultTimeout(10000)
  const errors = []
  page.on('pageerror', (error) => errors.push(error.message))
  await page.goto(`${origin}/dev.html?modes=menus&locale=en-US&role=viewer`)
  const kit = await (await page.waitForSelector('#kit')).contentFrame()
  await kit.waitForFunction(() => {
    const area = document.querySelector('[data-testid="html-source"]')
    return area && !area.disabled && area.value.includes('Spring concert')
  }, null, { timeout: 45000 })
  const mod = (await kit.evaluate(() => /Mac|iPhone|iPad/i.test(navigator.platform))) ? 'Meta' : 'Control'
  return { page, kit, mod, errors, source: kit.getByTestId('html-source') }
}

/** What the host saw: the document's changes (each with `dirty` and `revision`) and the files' versions. */
const written = (page) => page.evaluate(() => ({
  changed: window.devHost.changes.filter((change) => change?.dirty === true || (change?.revision ?? 0) !== 0).length,
  versions: [...window.devHost.files.values()].map((file) => file.version).join(','),
}))

const segments = {
  async open({ page, kit, errors }) {
    const before = await written(page)
    await wait(1000)
    step('open-no-notice', await kit.locator('.kui-toast').count() === 0, 'no toast on opening')
    step('open-no-dialog', await kit.getByRole('dialog').count() === 0, 'no dialog on opening')
    const preview = kit.getByTestId('html-preview-panel').getByTestId('kit-canvas-surface')
    const box = await preview.boundingBox()
    if (box) {
      await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2)
      await page.mouse.click(box.x + box.width / 3, box.y + box.height / 3)
    }
    await wait(800)
    const after = await written(page)
    step('open-writes-nothing', !!box && before.changed === 0 && after.changed === 0 && after.versions === before.versions,
      `changes marking the page dirty ${after.changed}, file versions ${before.versions} -> ${after.versions}`)
    step('open-no-page-errors', errors.length === 0, errors.join(' | '))
  },

  async source({ page, kit, mod, source }) {
    const before = await written(page)
    const original = await source.inputValue()
    step('source-read-only', await source.evaluate((area) => area.readOnly && !area.disabled), 'a read-only field, enabled for selecting')
    await source.click()
    const look = await source.evaluate((area) => {
      const style = getComputedStyle(area)
      return { focused: document.activeElement === area, caret: style.caretColor, outline: style.outlineStyle }
    })
    step('source-no-caret', look.focused && /^(transparent|rgba\(0, 0, 0, 0\))$/.test(look.caret), JSON.stringify(look))
    step('source-no-focus-ring', look.focused && look.outline === 'none', JSON.stringify(look))

    // Typing, Enter, Backspace and Delete change nothing.
    await source.press(`${mod}+Home`)
    await page.keyboard.type('xyz')
    await page.keyboard.press('Enter')
    await page.keyboard.press('Backspace')
    await page.keyboard.press('Backspace')
    await page.keyboard.press('Delete')
    await wait(300)
    step('source-typing', await source.inputValue() === original, 'typed keys leave the source as it was')

    // Mod+C copies the selection: the browser's copy goes ahead, and the selection stays.
    await source.evaluate((area) => {
      window.__copies = []
      window.addEventListener('copy', (event) => setTimeout(() => window.__copies.push(event.defaultPrevented)), { once: true })
      area.setSelectionRange(0, 15)
    })
    await page.keyboard.press(`${mod}+KeyC`)
    const copied = await kit.waitForFunction(() => window.__copies.length > 0, null, { timeout: 3000 }).then(() => kit.evaluate(() => window.__copies[0] === false), () => false)
    const kept = await source.evaluate((area) => [area.selectionStart, area.selectionEnd])
    step('source-copy', copied && kept[0] === 0 && kept[1] === 15, `copy went ahead ${copied}, selection ${JSON.stringify(kept)}`)

    // Mod+X cuts nothing; Mod+V pastes nothing.
    await page.keyboard.press(`${mod}+KeyA`)
    await page.keyboard.press(`${mod}+KeyX`)
    await wait(300)
    step('source-cut', await source.inputValue() === original, 'Mod+X leaves the source as it was')
    await source.evaluate((area) => area.setSelectionRange(0, 0))
    await page.keyboard.press(`${mod}+KeyV`)
    await wait(300)
    step('source-paste', await source.inputValue() === original, 'Mod+V leaves the source as it was')

    const after = await written(page)
    step('source-writes-nothing', before.changed === 0 && after.changed === 0 && after.versions === before.versions,
      `changes marking the page dirty ${after.changed}, file versions ${before.versions} -> ${after.versions}`)
  },

  async menus({ page, kit, mod, source }) {
    const before = await written(page)
    step('menus-no-edit-menu', await kit.locator('[data-kit-ui-id="menu:Edit"]').count() === 0, 'no Edit menu (Replace HTML…, Undo, Redo, Replace…)')
    // Find still finds in the source and selects the match there.
    await source.click()
    await source.press(`${mod}+KeyF`)
    const field = kit.getByTestId('html-find-bar-input')
    const opened = await field.waitFor({ state: 'visible', timeout: 5000 }).then(() => true, () => false)
    if (opened) await field.fill('card')
    const found = opened && await kit.waitForFunction(() => {
      const area = document.querySelector('[data-testid="html-source"]')
      return area && area.value.slice(area.selectionStart, area.selectionEnd) === 'card'
    }, null, { timeout: 5000 }).then(() => true, () => false)
    step('menus-find', found, 'Mod+F finds "card" in the source')
    // No Replace row: Mod+Alt+F opens none.
    if (opened) await field.press(`${mod}+Alt+KeyF`)
    await wait(500)
    step('menus-no-replace', await kit.getByTestId('html-find-bar-replace-input').count() === 0
      && await kit.getByTestId('html-find-bar-replace').count() === 0, 'the find bar has no Replace row')
    await kit.getByTestId('html-find-bar-close').click().catch(() => undefined)
    step('menus-no-dialog', await kit.getByRole('dialog').count() === 0, 'no Replace HTML dialog')
    const after = await written(page)
    step('menus-writes-nothing', before.changed === 0 && after.changed === 0 && after.versions === before.versions,
      `changes marking the page dirty ${after.changed}, file versions ${before.versions} -> ${after.versions}`)
  },
}

try {
  for (const name of chosen) {
    const viewer = await openViewer()
    try {
      await segments[name](viewer)
    } catch (error) {
      step(`${name}`, false, String(error?.stack ?? error))
    } finally {
      await viewer.page.context().close()
    }
  }
} finally {
  await browser.close()
  await server.close()
}
console.log(`${which}: ${failures ? `${failures} failed` : 'all passed'}`)
process.exit(failures ? 1 : 0)

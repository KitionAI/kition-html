// The editor's frame and menus as the frame redesign asks (H-UI1..n), through the development host
// in Chinese, 1280 px wide, with the host's File rows (`file-services=1`): the top bar holds only
// the menus, Comments, the save state, Ask Agent and More; File has each of the host's rows once and
// one Export; every menu row has an icon and the rows of a menu differ; the Chinese menus hold no
// English but names (HTML); Classic stays Classic at 1280 px and draws Undo once; focusing the
// preview from code draws no ring; the diagnostics bar speaks Chinese; an edit saves itself.
// node tests/frame-ui.mjs [chromium|webkit]. Run it with no HTTP proxy set.
import { chromium, webkit } from '@playwright/test'
import { createServer } from 'vite'

const which = process.argv[2] === 'webkit' ? 'webkit' : 'chromium'
const server = await createServer({ configFile: new URL('../vite.config.ts', import.meta.url).pathname, server: { port: 0, host: '127.0.0.1' }, logLevel: 'error' })
await server.listen()
const origin = `http://127.0.0.1:${server.httpServer.address().port}`
const browser = await (which === 'webkit' ? webkit : chromium).launch()
const page = await browser.newPage({ viewport: { width: 1280, height: 860 } })
page.setDefaultTimeout(15000)
const errors = []
let failures = 0
page.on('pageerror', (error) => errors.push(error.message))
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
/** The drawn icon of a button or menu row: its first svg's markup. */
const iconOf = (locator) => locator.evaluate((element) => element.querySelector('svg')?.innerHTML ?? '')
const closeMenus = async () => {
  await page.keyboard.press('Escape')
  await page.keyboard.press('Escape')
  await page.waitForTimeout(150)
}
const open = async (modes) => {
  await page.goto(`${origin}/dev.html?locale=zh-CN&modes=${modes}&file-services=1`)
  await kit.getByTestId('html-source').waitFor()
  await kit.locator('[data-testid="html-source"]:not([disabled])').waitFor()
  await page.waitForTimeout(800)
}
/** The visible rows of the menu a top-bar button opens: name, icon, whether it opens a submenu. */
const menuRows = async (id) => {
  await kit.locator(`.kui-frame-top [data-kit-ui-id="${id}"]`).first().click()
  const rows = kit.locator('[role="menu"]').last().locator('[role="menuitem"], [role="menuitemradio"], [role="menuitemcheckbox"]')
  await rows.first().waitFor()
  const found = []
  for (const row of await rows.all()) {
    if (!(await row.isVisible())) continue
    found.push({ name: (await row.innerText()).split('\n')[0].trim(), icon: await iconOf(row) })
  }
  await closeMenus()
  return found
}

try {
  await open('menus,classic')

  // H-UI1, H-UI8: the top bar holds the menus, then comments │ the save state, Ask Agent and More; nothing else.
  const top = kit.locator('.kui-frame-top')
  const buttons = await top.locator('button').evaluateAll((list) => list.map((button) => button.getAttribute('data-kit-ui-id') ?? button.getAttribute('data-testid')))
  step('the top bar holds only the menus, Comments, Ask Agent and More', JSON.stringify(buttons) === JSON.stringify(['menu:File', 'menu:Edit', 'command:view.comments', 'action:agent', 'action:more']), JSON.stringify(buttons))
  step('the top bar says Saved', (await kit.getByTestId('html-save-state').getAttribute('data-state')) === 'saved')
  step('Ask Agent keeps the shared wording', (await kit.getByTestId('html-ask-agent').innerText()).trim() === '询问 Agent')

  // H-UI2: every row of every menu has an icon, and the rows of one menu differ; no English but names.
  const bare = []
  const same = []
  const english = []
  const menus = {}
  for (const id of ['menu:File', 'menu:Edit']) {
    const rows = await menuRows(id)
    menus[id] = rows.map((row) => row.name)
    const seen = new Map()
    for (const row of rows) {
      if (!row.icon) bare.push(`${id}: ${row.name}`)
      if (row.icon && seen.has(row.icon)) same.push(`${id}: ${seen.get(row.icon)} = ${row.name}`)
      seen.set(row.icon, row.name)
      if (/[A-Za-z]{2,}/.test(row.name.replace(/HTML/g, ''))) english.push(`${id}: ${row.name}`)
    }
  }
  step('every menu row has an icon', bare.length === 0, bare.join(', '))
  step('the rows of a menu have different icons', same.length === 0, same.join(', '))
  step('the Chinese menus hold no English', english.length === 0, english.join(', '))
  // H-UI3: File holds each of the host's rows once, the page's Properties…, and one Export.
  const file = menus['menu:File']
  step('File holds each row once', new Set(file).size === file.length && file.includes('新建') && file.includes('属性…'), JSON.stringify(file))
  step('File has exactly one Export', file.filter((name) => name.startsWith('导出')).length === 1, JSON.stringify(file))
  step('Edit holds Replace HTML…, Undo, Redo, Find… and Replace…', ['替换 HTML…', '撤销', '重做', '查找…', '替换…'].every((name) => menus['menu:Edit'].includes(name)), JSON.stringify(menus['menu:Edit']))

  // H-UI4: a click on the preview puts the keyboard on the editor, and that draws no ring; nor does a focus() from code.
  await kit.getByTestId('html-preview').click({ position: { x: 12, y: 12 } })
  const clicked = await kit.locator('.kui-app').first().evaluate(() => {
    const target = document.activeElement ?? document.body
    const style = getComputedStyle(target)
    return style.outlineStyle !== 'none' && parseFloat(style.outlineWidth) > 0 ? `${target.className} ${style.outlineStyle} ${style.outlineWidth}` : ''
  })
  step('a click on the preview draws no focus ring', clicked === '', clicked)
  const coded = await kit.locator('.kui-app').first().evaluate((element) => {
    element.focus()
    const style = getComputedStyle(element)
    return style.outlineStyle !== 'none' && parseFloat(style.outlineWidth) > 0 ? `${style.outlineStyle} ${style.outlineWidth}` : ''
  })
  step('focusing the editor from code draws no ring', coded === '', coded)

  // H-UI5: the diagnostics bar says what it found in Chinese; the code and the file name stay.
  const source = kit.getByTestId('html-source')
  const original = await source.inputValue()
  await page.evaluate((text) => window.devHost.connection().ai.run([{ command: 'file.setSource', params: { source: text } }], false),
    original.replace('</body>', '<img src="missing-picture.jpg" alt=""></body>'))
  const diagnostics = kit.getByTestId('html-diagnostics')
  const said = await until(async () => /html\.resource-unavailable: 页面要加载 `missing-picture\.jpg`/.test(await diagnostics.innerText()))
  step('the diagnostics bar speaks Chinese', said, await diagnostics.innerText().catch(() => '(none)'))

  // H-UI6: an edit saves itself; the top bar says Saved again and offers no Save button.
  const version = () => page.evaluate(() => [...window.devHost.files.values()][0]?.version ?? 0)
  const before = await version()
  await page.evaluate((text) => window.devHost.connection().ai.run([{ command: 'file.setSource', params: { source: text } }], false), original.replace('</body>', '<p>Saved by itself</p></body>'))
  step('an edit saves without Save', await until(async () => (await version()) > before), `version ${before} → ${await version()}`)
  step('and the top bar says Saved', await until(async () => (await kit.getByTestId('html-save-state').getAttribute('data-state')) === 'saved'))
  step('no Save button left', (await kit.getByTestId('html-save').count()) === 0)

  // The shared shortcut writes the movie beside the saved page.
  const app = kit.locator('.kui-app').first()
  const mod = await app.evaluate(() => /Mac|iPhone|iPad/i.test(navigator.platform) ? 'Meta' : 'Control')
  await app.focus()
  await app.press(`${mod}+Shift+KeyE`)
  const dialog = kit.getByTestId('html-export-dialog')
  await dialog.waitFor()
  step('the export shortcut opens MP4', (await dialog.innerText()).includes('MP4'))
  for (const [field, value] of [['duration', '500'], ['fps', '2']]) {
    const input = kit.getByTestId(`html-export-dialog-field-${field}-input`)
    await input.fill(value)
    await input.press('Tab')
    step(`the dialog accepts ${field}`, (await input.inputValue()) === value)
  }
  const savedSource = await source.inputValue()
  await kit.getByTestId('html-export-dialog-export').click()
  const movieWritten = await until(() => page.evaluate(() => {
    const bytes = new Uint8Array(window.devHost.files.get('Sample.mp4')?.bytes ?? [])
    return bytes.length > 64 && new TextDecoder().decode(bytes.slice(4, 8)) === 'ftyp'
  }), 300)
  step('the dialog writes Sample.mp4', movieWritten)
  step('export preserves the page source', await source.inputValue() === savedSource)

  // H-UI7: Classic stays Classic at 1280 px on Edit, Undo drawn once (the history group), File opens the File menu.
  await open('classic,menus')
  await kit.getByTestId('ribbon-tab-Edit').click()
  await page.waitForTimeout(400)
  step('Classic stays Classic at 1280 px', (await kit.locator('.kui-app').first().getAttribute('data-mode')) === 'classic')
  step('Classic draws Undo once', (await kit.locator('[data-kit-ui-id="command:edit.undo"], [data-kit-ui-id="action:undo"]').count()) === 1)
  const classicFile = await menuRows('menu:File')
  step('Classic\'s File opens the File menu', classicFile.some((row) => row.name === '属性…'), JSON.stringify(classicFile.map((row) => row.name)))
  step('no page errors', errors.length === 0, errors.join(' | '))
} catch (error) {
  failures += 1
  console.log(`FAIL ${which} ${error instanceof Error ? error.message.split('\n')[0] : String(error)}`)
} finally {
  await browser.close()
  await server.close()
}
process.exit(failures ? 1 : 0)

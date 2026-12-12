// Comments on a page, through the development host: node tests/comments.mjs [chromium|webkit].
// The person starts a thread from the frame's comments panel; it sits at the middle of the
// preview's view and its pin is drawn there; a reply, resolve (the pin goes) and reopen (it comes
// back); the source and the HTML file stay as they were, the comment saves itself with the page's
// replica, and the page opened again shows the thread and its pin; a comment deleted, then the
// thread with its last comment. A person who may only comment (`?role=commenter`) starts a thread
// on the read-only page, written as them.
// Needs the engine and fonts built into public/ (pnpm run engine). Run it with no HTTP proxy set.
import { chromium, webkit } from '@playwright/test'
import { createServer } from 'vite'

const which = process.argv[2] === 'webkit' ? 'webkit' : 'chromium'
const server = await createServer({ configFile: new URL('../vite.config.ts', import.meta.url).pathname, server: { port: 0, host: '127.0.0.1' }, logLevel: 'error' })
await server.listen()
const origin = `http://127.0.0.1:${server.httpServer.address().port}`
const browser = await (which === 'webkit' ? webkit : chromium).launch()
const context = await browser.newContext({ viewport: { width: 1280, height: 860 } })
context.setDefaultTimeout(10000)
const page = await context.newPage()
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
const FILE = 'Sample.htm'
const ai = (steps) => page.evaluate(async (steps) => window.devHost.connection().ai.run(steps, false), steps)
const threads = async () => (await ai([{ command: 'comment.list', params: {} }])).completed[0].result.threads
const fileText = () => page.evaluate((path) => new TextDecoder().decode(window.devHost.files.get(path).bytes), FILE)
const near = (a, b, by = 3) => Math.abs(a - b) <= by
/** The preview's view: zoom and the page point at its top left (`data-view`). */
const view = async () => (await kit.getByTestId('html-preview-panel').getAttribute('data-view')).split(' ').map(Number)
/** Where page point (x, y) is on the screen. */
const screen = async (x, y) => {
  const box = await kit.getByTestId('html-preview').boundingBox()
  const [zoom, vx, vy] = await view()
  return { x: box.x + (x - vx) * zoom, y: box.y + (y - vy) * zoom }
}
/** Where a thread's pin points (its bottom-left corner), in page pixels; null without a pin. */
const pinAt = async (thread) => {
  const pin = kit.locator(`.html-comment-pin[data-thread="${thread}"]`)
  if ((await pin.count()) === 0) return null
  const box = await pin.boundingBox()
  return box ? { x: box.x, y: box.y + box.height } : null
}
async function opened(query) {
  await page.goto(`${origin}/dev.html?locale=en-US&modes=menus&replica=1${query}`)
  await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes(' open in '), null, { timeout: 90000 })
  await kit.getByTestId('html-source').waitFor()
  return until(async () => (await kit.getByTestId('html-preview-panel').getAttribute('data-view')) !== null, 200)
}
const panel = () => kit.getByTestId('html-comments-panel')
async function openPanel() {
  if ((await panel().count()) === 0) await kit.getByTestId('html-comments').click()
  return until(async () => (await panel().count()) === 1)
}
async function startThread(text) {
  const start = (await kit.getByTestId('html-comments-panel-new').count()) ? kit.getByTestId('html-comments-panel-new') : kit.getByTestId('html-comments-panel-empty-new')
  await start.click()
  const input = kit.getByTestId('html-comments-panel-composer-input')
  await until(async () => (await input.count()) === 1)
  await input.fill(text)
  await kit.getByTestId('html-comments-panel-composer-send').click()
}

try {
  step('the page opens', await opened(''))
  await kit.locator('[data-testid="html-source"]:not([disabled])').waitFor()
  const source = await kit.getByTestId('html-source').inputValue()
  const saved = await fileText()
  step('the comments button is in the top bar', (await kit.locator('.kui-frame-top [data-testid="html-comments"]').count()) === 1)

  // Add: a new thread from the panel goes at the middle of the preview's view.
  step('the comments panel opens', await openPanel())
  await startThread('Is the heading big enough?')
  step('the engine holds the thread', await until(async () => (await threads()).length === 1))
  let [thread] = await threads()
  step('at a point of the page', thread.anchor.page === 'page' && Number.isFinite(thread.anchor.point?.x) && Number.isFinite(thread.anchor.point?.y) && thread.page === 'page', JSON.stringify(thread.anchor))
  step('with its text', thread.comments.length === 1 && thread.comments[0].body === 'Is the heading big enough?', JSON.stringify(thread.comments))
  step('the panel lists it', await until(async () => (await panel().textContent()).includes('Is the heading big enough?')))
  step('the pin shows at its point', await until(async () => {
    const pin = await pinAt(thread.id)
    const spot = await screen(thread.anchor.point.x, thread.anchor.point.y)
    return pin && near(pin.x, spot.x) && near(pin.y, spot.y)
  }), JSON.stringify({ pin: await pinAt(thread.id), spot: await screen(thread.anchor.point.x, thread.anchor.point.y) }))
  step('the source is unchanged', (await kit.getByTestId('html-source').inputValue()) === source)

  // An agent's thread at a point of its own: the pin follows the view as it scrolls.
  await ai([{ command: 'comment.add', params: { anchor: { page: 'page', point: { x: 30, y: 40 }, label: 'Heading' }, body: 'From the agent' } }])
  const agents = (await threads()).find((item) => item.comments[0]?.body === 'From the agent')
  step('an agent adds a thread at a point', agents?.anchor.point.x === 30 && agents?.anchor.point.y === 40, JSON.stringify(agents?.anchor))
  step('its pin is at that point', await until(async () => {
    const pin = await pinAt(agents.id)
    const spot = await screen(30, 40)
    return pin && near(pin.x, spot.x) && near(pin.y, spot.y)
  }))

  // Reply.
  await kit.getByTestId('html-comments-panel-thread-body').first().click()
  const reply = kit.getByTestId('html-comments-panel-thread-reply-input').first()
  step('the thread takes a reply', await until(async () => (await reply.count()) === 1))
  await reply.fill('Yes, at this size.')
  await kit.getByTestId('html-comments-panel-thread-reply-send').first().click()
  step('the reply is in the thread', await until(async () => (await threads()).find((item) => item.id === thread.id)?.comments.length === 2))

  // Resolve: the pin goes; reopen: it comes back.
  await kit.getByTestId('html-comments-panel-thread-resolve').first().click()
  step('resolve marks the thread resolved', await until(async () => (await threads()).find((item) => item.id === thread.id)?.resolved === true))
  step('a resolved thread has no pin', await until(async () => (await pinAt(thread.id)) === null))
  await kit.getByTestId('html-comments-panel-filter-all').click().catch(() => undefined)
  await kit.getByTestId('html-comments-panel-thread-body').first().click()
  await kit.getByTestId('html-comments-panel-thread-resolve').first().click()
  step('reopen marks it open', await until(async () => (await threads()).find((item) => item.id === thread.id)?.resolved === false))
  step('and its pin is back', await until(async () => (await pinAt(thread.id)) !== null))

  // The comments save themselves with the page's replica; the HTML file is the same bytes.
  step('the page saves itself', await until(async () => page.evaluate(() => window.devHost.changes.at(-1)?.dirty === false), 100))
  step('the HTML file holds no comment', (await fileText()) === saved && !(await fileText()).includes('heading big enough'))
  await page.evaluate(() => window.devHost.reload())
  await kit.locator('[data-testid="html-source"]:not([disabled])').waitFor({ timeout: 60000 })
  step('reopened, the page keeps the threads', await until(async () => {
    const kept = await threads()
    return kept.length === 2 && kept.find((item) => item.id === thread.id)?.comments.map((comment) => comment.body).join('|') === 'Is the heading big enough?|Yes, at this size.'
  }, 200))
  step('reopened, its pin shows', await until(async () => (await pinAt(thread.id)) !== null, 200))
  step('reopened, the panel shows the thread', (await openPanel()) && (await until(async () => (await panel().textContent()).includes('Is the heading big enough?'))))

  // Delete: the agent's thread whole, then the reply, then the thread with its last comment. A
  // whole thread is deleted through the editor (the host's `origin: 'system'`), as the person's
  // editor deletes it: comment.delete is the editor's command, closed to agents.
  await page.evaluate(async (id) => window.devHost.connection().ai.run([{ command: 'comment.delete', params: { id } }], false, { origin: 'system' }), agents.id)
  step('a thread is deleted whole', await until(async () => (await threads()).length === 1))
  await kit.getByTestId('html-comments-panel-thread-body').first().click()
  const deletes = kit.getByTestId('html-comments-panel-thread-delete')
  step('the person may delete their comments', await until(async () => (await deletes.count()) === 2))
  await deletes.nth(1).click()
  step('the reply is deleted', await until(async () => (await threads())[0]?.comments.length === 1))
  await kit.getByTestId('html-comments-panel-thread-body').first().click().catch(() => undefined)
  await until(async () => (await deletes.count()) === 1)
  await deletes.first().click()
  step('deleting the last comment deletes the thread', await until(async () => (await threads()).length === 0))
  step('its pin goes', await until(async () => (await pinAt(thread.id)) === null))
  step('the source is still unchanged', (await kit.getByTestId('html-source').inputValue()) === source)

  // A person who may only comment: the page is read-only, a thread on it is theirs.
  step('opens as a commenter', await opened('&role=commenter'))
  step('the commenter has the comments panel', await openPanel())
  await startThread('A commenter\'s question')
  step('the commenter\'s thread is written', await until(async () => (await threads()).some((item) => item.comments[0]?.body === 'A commenter\'s question')))
  const theirs = (await threads()).find((item) => item.comments[0]?.body === 'A commenter\'s question')
  step('written as the commenter', theirs?.comments[0].author === 'dev-commenter', JSON.stringify(theirs?.comments))
  step('the commenter\'s source stays read-only', (await kit.getByTestId('html-source').getAttribute('readonly')) !== null)
  step('no page errors', errors.length === 0, errors.join(' | '))
} catch (error) {
  failures += 1
  console.log(`FAIL ${which} ${error instanceof Error ? error.message.split('\n')[0] : String(error)}`)
} finally {
  await browser.close()
  await server.close()
}
process.exit(failures ? 1 : 0)

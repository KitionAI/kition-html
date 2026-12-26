import assert from 'node:assert/strict'
import { mkdir } from 'node:fs/promises'
import { chromium, webkit, expect } from '@playwright/test'
import { createServer } from 'vite'

const which = process.argv[2]
const server = await createServer({ root: new URL('..', import.meta.url).pathname, configFile: new URL('../vite.config.ts', import.meta.url).pathname, server: { port: 0, host: '127.0.0.1' }, logLevel: 'error' })
await server.listen()
const browser = await ({ chromium, webkit })[which].launch()
const page = await browser.newPage({ viewport: { width: 1280, height: 800 } })
const kit = page.frameLocator('#kit')
const field = kit.getByTestId('html-source')
const peer = { principal: 'ada', name: 'Ada', color: '#2563eb', selection: [] }
const caret = offset => ({ object: 'page', field: 'source', offset })
const lease = { scope: 'page', holder: { principalId: 'ada', name: 'Ada', color: peer.color, self: false } }
const output = () => page.evaluate(async () => {
  const host = window.devHost, conn = host.connection()
  await conn.save()
  return {
    file: [...new Uint8Array(host.files.get('Sample.htm').bytes)],
    picture: (await conn.ai.preview(256)).png,
    thumbnail: (await conn.ai.preview(160)).png,
  }
})
// Open the most recent saved pair in a second Wasm engine. Deliver its exact ordered batch.
function remoteEdit(source, seq) {
  return page.evaluate(async ([source, seq]) => {
    const { default: init, HtmlDocument } = await import('/engine/kition_html_kit.js')
    await init()
    const snap = window.devHost.history.kdmState('Sample.htm')
    const file = window.devHost.files.get('Sample.htm')
    const doc = HtmlDocument.openWithKdmState('Sample.htm', new Uint8Array(file.bytes), new Uint8Array(snap.snapshot), new Uint8Array(snap.blobs))
    try {
      doc.startLive(BigInt(seq-1))
      doc.execute('file.setSource', JSON.stringify({ source }))
      await window.devHost.connection().live.receive(seq, doc.exportLive().buffer, new ArrayBuffer(0))
    } finally { doc.free() }
  }, [source, seq])
}

const dir = 'test-results/html-live-' + which
async function picture(locator, scheme, kind, opacity) {
  const box = await locator.boundingBox()
  assert(box?.width > 0 && box.height > 0)
  const clip = { x: Math.floor(box.x), y: Math.floor(box.y), width: Math.ceil(box.width), height: Math.ceil(box.height) }
  const clean = await page.screenshot({ clip, style: '.kui-collaboration-overlay {visibility:hidden!important}' })
  const marked = await page.screenshot({ clip, path: dir + '/' + scheme + '-' + kind + '.png' })
  const count = await page.evaluate(async ([first, second, alpha]) => {
    async function pixels(data) {
      const img = new Image()
      img.src = 'data:image/png;base64,' + data
      await img.decode()
      const canvas = document.createElement('canvas')
      canvas.width = img.width
      canvas.height = img.height
      const ctx = canvas.getContext('2d')
      ctx.drawImage(img, 0, 0)
      return ctx.getImageData(0, 0, img.width, img.height).data
    }
    const [a, b] = await Promise.all([pixels(first), pixels(second)])
    let matches = 0
    for (let i = 0; i < a.length; i += 4) {
      if ([37, 99, 235].every((v, j) => Math.abs(b[i+j] - (alpha*v + (1-alpha)*a[i+j])) < 4)
          && [0,1,2].some(j => Math.abs(b[i+j]-a[i+j]) > 8)) matches++
    }
    return matches
  }, [clean.toString('base64'), marked.toString('base64'), opacity])
  assert(count >= 8, scheme + ' ' + kind + ' has ' + count + ' collaborator-coloured pixels')
}
try {
  await page.addInitScript(() => {
    window.kdmStateEdits = 0
    window.leaseEvents = []
    const send = MessagePort.prototype.postMessage
    MessagePort.prototype.postMessage = function(message, ...args) {
      if (message?.method === 'kdmState/changed') window.kdmStateEdits++
      if (['host/leaseAcquire', 'host/leaseRelease'].includes(message?.method)) window.leaseEvents.push([message.method, message.params.scope])
      return send.call(this, message, ...args)
    }
  })
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port + '/dev.html?modes=menus&locale=en-US&kdm-state=1&live=1&presence=1&leases=1')
  await expect(field).toBeEnabled({ timeout: 45000 })
  // The host says so once it started live editing (`live.start`). Text typed before that is part of what
  // the document starts with: the editor hands over no change for it, which this test waits for below.
  await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes(' open in '), null, { timeout: 90000 })
  assert(await page.evaluate(() => window.devHost.connection().capabilities.includes('live-editing')), 'editor negotiated ordered editing')
  const original = '<p>🌱 shared page</p>\n' + '<p>body</p>\n'.repeat(60)
  await field.fill(original)
  await expect.poll(() => field.evaluate(el => el.ownerDocument.defaultView.kdmStateEdits)).toBeGreaterThan(0)
  await page.evaluate(async () => {
    const live = window.devHost.connection().live
    const batch = await live.export()
    await live.accept(1, batch.changes)
  })
  const plain = await output()
  assert(plain.picture && plain.thumbnail && plain.file.length)
  await field.evaluate(el => { el.focus(); el.setSelectionRange(3, 5, 'backward'); el.scrollTop = 0; el.dispatchEvent(new Event('select', { bubbles: true })) })
  await expect.poll(() => page.evaluate(() => window.devHost.presences.at(-1)?.textRange)).toEqual({ anchor: caret(4), focus: caret(3) })
  await mkdir(dir, { recursive: true })
  for (const scheme of ['light','dark']) {
    await page.evaluate(s => window.devHost.setScheme(s), scheme)
    await kit.locator('html[data-color-scheme="' + scheme + '"]').waitFor()
    for (const kind of ['caret', 'range', 'lease']) {
      const presence = kind === 'range' ? { textRange: { anchor: caret(5), focus: caret(10) } } : kind === 'caret' ? { caret: caret(6) } : {}
      await page.evaluate(([p, leases]) => window.devHost.setPeers([p], leases), [{ ...peer, ...presence }, kind === 'lease' ? [lease] : []])
      const mark = kit.locator('[data-mark="' + kind + '"]').first()
      await mark.waitFor()
      await picture(mark, scheme, kind, kind === 'range' ? 0.32 : 1)
      if (kind === 'caret') {
        const b = await mark.boundingBox()
        await page.mouse.move(b.x+1, b.y+3)
        await expect(mark.locator('.kui-collaborator-flag')).toHaveText('Ada')
        await picture(mark.locator('.kui-collaborator-flag'), scheme, 'name', 1)
        await field.evaluate(el => { el.scrollTop = el.scrollHeight })
        await expect(mark).toHaveCount(0)
        await field.evaluate(el => { el.scrollTop = 0 })
        await expect(mark).toBeVisible()
      }
    }
  }
  // The same-page replacement cannot start. The holder, version and personal undo stay intact.
  const state = () => page.evaluate(async () => {
    const c = window.devHost.connection(), inspected = await c.ai.inspect({ origin: 'system' })
    return [[...new Uint8Array(await c.kdmState.version())], (inspected.details ?? inspected).canUndo]
  })
  const before = await state()
  const replace = kit.getByTestId('html-cmd-file.setSource')
  const openReplacement = async () => {
    if (await replace.isVisible()) return replace.click()
    await kit.locator('.kui-frame-top [data-kit-ui-id="menu:Edit"]').first().click()
    await kit.getByText('Replace HTML…', { exact: true }).filter({ visible: true }).first().click()
  }
  await openReplacement()
  await expect(page.locator('#status')).toContainText('Ada')
  await expect(kit.getByRole('dialog')).toHaveCount(0)
  assert.deepEqual(await state(), before)
  await assert.rejects(page.evaluate(() => window.devHost.connection().ai.run([{ command: 'file.setSource', params: { source: '<p>lost</p>' } }], false)), /held|lease|editing/i)
  await expect(page.locator('#status')).toContainText('Ada')
  assert.equal(await page.locator('#status span').last().evaluate(el => el.style.color), 'rgb(37, 99, 235)')
  assert.deepEqual(await state(), before)
  await expect(field).toHaveValue(original)
  await page.evaluate(() => window.devHost.setScheme('light'))
  assert.deepEqual(await output(), plain)
  await page.emulateMedia({ media: 'print' })
  await expect(kit.locator('[data-mark="lease"]')).toBeHidden()
  const printed = await kit.locator('.html-editor').screenshot()
  await page.evaluate(() => window.devHost.setPeers([], []))
  await expect(kit.locator('[data-mark="lease"]')).toHaveCount(0)
  assert((await kit.locator('.html-editor').screenshot()).equals(printed), 'printed page pixels are byte-identical')
  await page.emulateMedia({ media: 'screen' })
  await openReplacement()
  await expect(kit.getByRole('dialog')).toBeVisible()
  const leaseEvents = () => field.evaluate(el => el.ownerDocument.defaultView.leaseEvents)
  const during = await leaseEvents()
  assert.deepEqual(during.at(-1), ['host/leaseAcquire', 'page'])
  await kit.getByRole('button', { name: 'Cancel', exact: true }).click()
  await expect.poll(leaseEvents).toEqual([...during, ['host/leaseRelease', 'page']])
  assert.deepEqual(await state(), before)

  // Keep the host viewport fixed when its two-line refusal changes to a one-line
  // dirty status. Measure a remote edit while the user has zoomed and panned.
  await page.locator('header').evaluate(el => { el.style.height = getComputedStyle(el).height })
  const preview = kit.getByTestId('html-preview-panel')
  const canvas = preview.locator('canvas').first()
  await canvas.evaluate(el => {
    const box = el.getBoundingClientRect()
    const point = { clientX: box.x + box.width / 2, clientY: box.y + box.height / 2 }
    el.dispatchEvent(new WheelEvent('wheel', { ...point, bubbles: true, ctrlKey: true, deltaY: -120 }))
    el.dispatchEvent(new WheelEvent('wheel', { ...point, bubbles: true, deltaY: 30 }))
  })
  await expect.poll(async () => Number((await preview.getAttribute('data-view')).split(' ')[0])).toBeGreaterThan(2)

  // A real second engine authors a batch while the textarea owns an active composition.
  await field.evaluate(el => {
    el.focus()
    el.setSelectionRange(7, 11, 'backward')
    el.scrollTop = 40
    el.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true, data: '' }))
  })
  const view = await kit.getByTestId('html-preview-panel').getAttribute('data-view')
  const remote = original.replace('<p>', '<p>peer ')
  await remoteEdit(remote, 2)
  await expect(field).toBeFocused()
  await expect(field).toHaveValue(original)
  assert.deepEqual(await field.evaluate(el => [el.selectionStart, el.selectionEnd, el.selectionDirection, el.scrollTop]), [7,11,'backward',40])
  await field.evaluate(el => el.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true, data: '' })))
  await expect(field).toHaveValue(remote)
  assert.deepEqual(await field.evaluate(el => [el.selectionStart, el.selectionEnd, el.selectionDirection, el.scrollTop]), [12,16,'backward',40])
  assert.equal(await kit.getByTestId('html-preview-panel').getAttribute('data-view'), view)
  const checkpointVersion = await page.evaluate(async () => {
    const conn = window.devHost.connection()
    await conn.save()
    const version = [...new Uint8Array(await conn.kdmState.version())]
    await window.devHost.reload()
    return version
  })
  await expect(field).toHaveValue(remote)
  const reopened = await page.evaluate(async () => {
    const conn = window.devHost.connection()
    return { version: [...new Uint8Array(await conn.kdmState.version())], pending: (await conn.live.export()).changes.byteLength }
  })
  assert.deepEqual(reopened, { version: checkpointVersion, pending: 0 })
  assert.equal(await field.evaluate(el => el.ownerDocument.defaultView.kdmStateEdits), 0)

  // The reloaded connection starts at its checkpoint. Delete the selected text while
  // the pointer still owns a drag. Release collapses the selection at the deletion.
  const start = remote.indexOf('shared')
  await field.evaluate((el, start) => {
    el.focus()
    el.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, pointerId: 1 }))
    el.setSelectionRange(start, start + 6)
  }, start)
  await remoteEdit(remote.replace('shared', ''), 1)
  await expect(field).toHaveValue(remote)
  await field.evaluate(el => el.dispatchEvent(new PointerEvent('pointerup', { bubbles: true, pointerId: 1 })))
  await expect(field).toHaveValue(remote.replace('shared', ''))
  assert.deepEqual(await field.evaluate(el => [el.selectionStart,el.selectionEnd]), [start,start])

  // Commit a nonempty preedit after a remote insertion at another position.
  await page.evaluate(() => window.devHost.connection().save())
  const visible = await field.inputValue()
  const typed = visible.replace('page', '文')
  await field.evaluate((el, value) => {
    el.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }))
    el.setRangeText('文', el.value.indexOf('page'), el.value.indexOf('page') + 4, 'end')
    el.dispatchEvent(new InputEvent('input', { bubbles: true, data: '文', inputType: 'insertCompositionText', isComposing: true }))
    if (el.value !== value) throw new Error('preedit was interrupted')
  }, typed)
  const other = visible.replace('peer', 'other')
  await remoteEdit(other, 2)
  await expect(field).toHaveValue(typed)
  await field.evaluate(el => el.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true, data: '文' })))
  await expect(field).toHaveValue(other.replace('page', '文'))
  await expect(field).toBeFocused()
  assert.deepEqual(await field.evaluate(el => [el.selectionStart, el.selectionEnd]), Array(2).fill(other.indexOf('page') + 1))
  await page.evaluate(async () => {
    const live = window.devHost.connection().live
    const batch = await live.export()
    await live.accept(3, batch.changes)
  })

  // A focused textarea's platform shortcuts must use personal ordered history.
  const mod = await page.evaluate(() => /Mac/.test(navigator.platform) ? 'Meta' : 'Control')
  await field.press(mod + '+z')
  await expect(field).toHaveValue(other)
  await field.press(mod + '+Shift+z')
  await expect(field).toHaveValue(other.replace('page', '文'))

  // Replace HTML holds the page during its multiline draft, while another
  // writer can still type source. Applying must retain both edits and all line breaks.
  const checkpointSeq = await page.evaluate(async () => {
    const conn = window.devHost.connection()
    const batch = await conn.live.export()
    const seq = batch.changes.byteLength ? 4 : 3
    if (seq === 4) await conn.live.accept(seq, batch.changes)
    await conn.save()
    return seq
  })
  const prior = await field.inputValue()
  await openReplacement()
  const dialog = kit.getByRole('dialog')
  const draft = dialog.getByRole('textbox')
  await expect(draft).toHaveValue(prior)
  const replacement = prior.replace('body', 'draft')
  await draft.fill(replacement)
  await remoteEdit(prior.replace('other', 'team'), checkpointSeq + 1)
  await expect(draft).toBeFocused()
  await expect(draft).toHaveValue(replacement)
  const heldEvents = await leaseEvents()
  assert.deepEqual(heldEvents.at(-1), ['host/leaseAcquire', 'page'])
  await dialog.getByTestId('command-dialog-run').click()
  await expect(dialog).toHaveCount(0)
  await expect(field).toHaveValue(replacement.replace('other', 'team'))
  await expect.poll(leaseEvents).toEqual([...heldEvents, ['host/leaseRelease', 'page']])

  await page.goto(page.url() + '&role=viewer')
  await expect(field).toHaveJSProperty('readOnly', true)
  await expect(field).toBeEnabled({ timeout: 45000 })
  await field.evaluate(el => { el.focus(); el.setSelectionRange(1,4,'backward'); el.dispatchEvent(new Event('select', { bubbles: true })) })
  await expect.poll(() => page.evaluate(() => window.devHost.presences.at(-1)?.textRange)).toEqual({ anchor: caret(4), focus: caret(1) })
  await page.evaluate(p => window.devHost.connection().historyAuthors.show([{ author: p, objects: ['page'] }]), peer)
  await expect(kit.locator('[data-mark="history"]')).toBeVisible()
  await page.evaluate(() => window.devHost.connection().historyAuthors.clear())
  await expect(kit.locator('[data-mark="history"]')).toHaveCount(0)
} finally {
  await browser.close()
  await server.close()
}

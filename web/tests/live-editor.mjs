import assert from 'node:assert/strict'
import { mkdir } from 'node:fs/promises'
import { chromium, webkit, expect } from '@playwright/test'
import { createServer } from 'vite'

const which = process.argv[2]
const server = await createServer({ configFile: new URL('../vite.config.ts', import.meta.url).pathname, server: { port: 0, host: '127.0.0.1' }, logLevel: 'error' })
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
    picture: (await conn.ai.run([{ command: 'file.render', params: { maxSize: 256 } }], false)).completed[0].result.png,
    thumbnail: (await conn.ai.preview(160)).png,
  }
})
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
    window.replicaEdits = 0
    const send = MessagePort.prototype.postMessage
    MessagePort.prototype.postMessage = function(message, ...args) {
      if (message?.method === 'replica/changed') window.replicaEdits++
      return send.call(this, message, ...args)
    }
  })
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port + '/dev.html?locale=en-US&replica=1&live=1&presence=1&leases=1')
  await expect(field).toBeEnabled({ timeout: 45000 })
  assert(await page.evaluate(() => window.devHost.connection().capabilities.includes('live-editing')), 'editor negotiated ordered editing')
  const original = '<p>🌱 shared page</p>\n' + '<p>body</p>\n'.repeat(60)
  await field.fill(original)
  await expect.poll(() => field.evaluate(el => el.ownerDocument.defaultView.replicaEdits)).toBeGreaterThan(0)
  await page.evaluate(async () => {
    const live = window.devHost.connection().live
    const batch = await live.export()
    await live.accept(1, batch.changes)
  })
  const plain = await output()
  assert(plain.picture && plain.thumbnail && plain.file.length)
  await field.evaluate(el => { el.focus(); el.setSelectionRange(3, 5, 'backward'); el.dispatchEvent(new Event('select', { bubbles: true })) })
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
      }
    }
  }
  // The same-page replacement cannot start. The holder, version and personal undo stay intact.
  const state = () => page.evaluate(async () => {
    const c = window.devHost.connection(), inspected = await c.ai.inspect()
    return [[...new Uint8Array(await c.replica.version())], (inspected.details ?? inspected).canUndo]
  })
  const before = await state()
  await assert.rejects(page.evaluate(() => window.devHost.connection().ai.run([{ command: 'file.setSource', params: { source: '<p>lost</p>' } }], false)), /held|lease|editing/i)
  await expect(page.locator('#status')).toContainText('Ada')
  assert.equal(await page.locator('#status span').last().evaluate(el => el.style.color), 'rgb(37, 99, 235)')
  assert.deepEqual(await state(), before)
  await expect(field).toHaveValue(original)
  await page.evaluate(() => window.devHost.setScheme('light'))
  assert.deepEqual(await output(), plain)
  await page.emulateMedia({ media: 'print' })
  await expect(kit.locator('[data-mark="lease"]')).toBeHidden()
  await page.emulateMedia({ media: 'screen' })
  await page.evaluate(() => window.devHost.setPeers([], []))

  // A real second engine authors a batch while the textarea owns an active composition.
  await field.evaluate(el => {
    el.focus()
    el.setSelectionRange(7, 11, 'backward')
    el.scrollTop = 40
    el.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true, data: '' }))
  })
  const view = await kit.getByTestId('html-preview-panel').getAttribute('data-view')
  const remote = original.replace('<p>', '<p>peer ')
  await page.evaluate(async source => {
    const { default: init, HtmlDocument } = await import('/engine/kition_html_kit.js')
    await init()
    const snap = window.devHost.history.replica('Sample.htm')
    const doc = HtmlDocument.openWithReplica('Sample.htm', new Uint8Array(), new Uint8Array(snap.snapshot), new Uint8Array())
    try {
      doc.startLive(1n)
      doc.execute('file.setSource', JSON.stringify({ source }))
      await window.devHost.connection().live.receive(2, doc.exportLive().buffer, new ArrayBuffer(0))
    } finally { doc.free() }
  }, remote)
  await expect(field).toBeFocused()
  await expect(field).toHaveValue(original)
  assert.deepEqual(await field.evaluate(el => [el.selectionStart, el.selectionEnd, el.selectionDirection, el.scrollTop]), [7,11,'backward',40])
  await field.evaluate(el => el.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true, data: '' })))
  await expect(field).toHaveValue(remote)
  assert.deepEqual(await field.evaluate(el => [el.selectionStart, el.selectionEnd, el.selectionDirection, el.scrollTop]), [12,16,'backward',40])
  assert.equal(await kit.getByTestId('html-preview-panel').getAttribute('data-view'), view)
  await page.evaluate(async () => { await window.devHost.connection().save(); await window.devHost.reload() })
  await expect(field).toHaveValue(remote)
  assert.equal(await field.evaluate(el => el.ownerDocument.defaultView.replicaEdits), 0)
} finally {
  await browser.close()
  await server.close()
}

import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import init, { HtmlDocument } from '../public/engine/kition_html_kit.js'

await init({ module_or_path: await readFile(new URL('../public/engine/kition_html_kit_bg.wasm', import.meta.url)) })
const name = 'Shared.htm'
const initial = '\ufeff<main>\r\n<p>one 🌱</p><p>one two</p></main>'
const run = (doc, command, params = {}) => JSON.parse(doc.execute(command, JSON.stringify(params)))
const source = doc => JSON.parse(doc.inspect()).source
const write = (doc, source) => run(doc, 'file.setSource', { source })
const a = HtmlDocument.open(name, new TextEncoder().encode(initial))
const docs = [a]
let seq = 0n

function join() {
  const file = a.save(name), snapshot = a.snapshot(), version = a.version()
  const doc = HtmlDocument.openWithKdmState(name, file, snapshot, a.blobs())
  docs.push(doc)
  assert.deepEqual(doc.save(name), file)
  assert.deepEqual(doc.version(), version)
  assert.deepEqual(doc.snapshot(), snapshot)
  assert.deepEqual(doc.blobs(), a.blobs())
  assert.deepEqual(doc.exportChanges(new Uint8Array()), a.exportChanges(new Uint8Array()))
  assert.deepEqual(JSON.parse(new TextDecoder().decode(doc.exportChanges(version))).changes, [])
  doc.startLive(seq)
  assert.equal(doc.exportLive().length, 0)
  return doc
}
function submit(writer) {
  const bytes = writer.exportLive()
  assert(bytes.length > 0)
  ++seq
  for (const reader of docs) if (reader !== writer) reader.receiveLive(seq, bytes)
  writer.acceptLive(seq, bytes)
}
function agree(expected) {
  for (const doc of docs) {
    assert.deepEqual(doc.snapshot(), a.snapshot())
    assert.deepEqual(doc.version(), a.version())
    assert.deepEqual(doc.blobs(), a.blobs())
    assert.deepEqual(doc.save(name), a.save(name))
    assert.equal(doc.exportLive().length, 0)
    if (expected !== undefined) assert.equal(source(doc), expected)
  }
}

try {
  a.startLive(seq)
  const b = join()
  run(a, 'edit.replace', { text: 'one', replacement: 'red', all: true })
  write(b, initial.replace('two', 'two B'))
  submit(a)
  submit(b)
  agree(initial.replaceAll('one', 'red').replace('two', 'two B'))
  run(a, 'edit.undo')
  submit(a)
  agree(initial.replace('two', 'two B'))

  const c = join(), base = source(a)
  write(b, base.replace('🌱', '🌱乙'))
  write(c, base.replace('🌱', '🌱丙'))
  assert.deepEqual(JSON.parse(a.touchedObjects([b.exportLive()])), [['page']])
  submit(b)
  submit(c)
  agree(base.replace('🌱', '🌱乙丙'))
  // A pending input was authored against the source still visible during an IME.
  const visible = source(c)
  write(a, visible.replace('two', 'REMOTE two'))
  submit(a)
  run(c, 'file.setSource', { base: visible, source: visible.replace('🌱', '文🌱') })
  submit(c)
  agree(visible.replace('two', 'REMOTE two').replace('🌱', '文🌱'))

  // HTML elements are source spans. Reordering a pair merges with an edit to a third
  // element. Deleting a parent span drops its original characters, while a simultaneous
  // text insertion within it survives as source at the deletion boundary.
  const tree = '<main><a>x</a><b>y</b><i>z</i></main>'
  write(a, tree)
  submit(a)
  write(b, tree.replace('<a>x</a><b>y</b>', '<b>y</b><a>x</a>'))
  write(c, tree.replace('>z<', '>Z<'))
  submit(b)
  submit(c)
  const reordered = '<main><b>y</b><a>x</a><i>Z</i></main>'
  agree(reordered)
  write(a, reordered.replace('<a>x</a>', ''))
  write(b, reordered.replace('>x<', '>x!<'))
  submit(a)
  submit(b)
  agree('<main><b>y</b>!<i>Z</i></main>')

  let seed = 711
  const draw = n => ((seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0) % n)
  for (let i = 0; i < 36; i++) {
    const order = [...docs]
    for (const doc of docs) {
      const old = source(doc)
      const at = old.indexOf(draw(2) ? '</i>' : '</main>')
      write(doc, old.slice(0, at) + String.fromCharCode(97 + draw(26)) + old.slice(at))
    }
    while (order.length) submit(order.splice(draw(order.length), 1)[0])
    if (draw(3) === 0) {
      const writer = docs[draw(docs.length)]
      run(writer, 'edit.undo')
      submit(writer)
    }
    agree()
  }
  join()
  agree()
} finally {
  for (const doc of docs) doc.free()
}

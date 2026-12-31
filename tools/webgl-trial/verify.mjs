// Node 24. Verify a 600 x 400 render of cube.js with the canvas at (0, 0).
// Run node verify.mjs <picture.png> or node verify.mjs --self-test.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { crc32, inflateSync } from 'node:zlib'

const width = 600, height = 400
// A 50 degree vertical field of view, square pixels (600/400 = 1.5). The only
// visible face is the front of the unit box, at z = 0.5, 3.5 units from the eye.
const radius = (height / 2) * 0.5 / ((4 - 0.5) * Math.tan(25 * Math.PI / 180))
// three.js r186 ShaderLib/meshnormal.glsl.js writes 0.5 * normal + 0.5 directly,
// without an sRGB transfer. WebGLBackground clears opaque black by default.
const face = [128, 128, 255, 255], background = [0, 0, 0, 255]

function paeth(a, b, c) {
  const p = a + b - c, da = Math.abs(p - a), db = Math.abs(p - b), dc = Math.abs(p - c)
  return da <= db && da <= dc ? a : db <= dc ? b : c
}

// The kit writes 8-bit non-interlaced RGB or RGBA. Keep this probe dependency-free.
function decode(png) {
  assert.equal(png.subarray(0, 8).toString('hex'), '89504e470d0a1a0a', 'PNG signature')
  const chunks = []
  let channels, ended = false
  for (let pos = 8; pos < png.length;) {
    assert.ok(pos + 12 <= png.length, 'truncated PNG chunk')
    const length = png.readUInt32BE(pos)
    const kind = png.toString('latin1', pos + 4, pos + 8)
    const end = pos + 8 + length
    assert.ok(end + 4 <= png.length, 'truncated PNG chunk')
    assert.equal(crc32(png.subarray(pos + 4, end)), png.readUInt32BE(end), kind + ' checksum')
    const data = png.subarray(pos + 8, end)
    if (kind === 'IHDR') {
      assert.ok(pos === 8 && length === 13, 'PNG header')
      assert.deepEqual([data.readUInt32BE(0), data.readUInt32BE(4)], [width, height], 'image size')
      assert.ok(data[8] === 8 && [2, 6].includes(data[9]) && data.readUIntBE(10, 3) === 0, 'expected 8-bit RGB(A), no interlacing')
      channels = data[9] === 6 ? 4 : 3
    } else if (kind === 'IDAT') chunks.push(data)
    else if (kind === 'IEND') {
      assert.ok(length === 0 && end + 4 === png.length, 'PNG end')
      ended = true
    } else if (kind === 'tRNS') throw Error('use RGBA for transparency')
    else if (kind !== 'PLTE' && /^[A-Z]/.test(kind)) throw Error('unsupported PNG chunk ' + kind)
    pos = end + 4
  }
  assert.ok(channels && chunks.length && ended, 'incomplete PNG')
  const stride = width * channels, size = (stride + 1) * height
  const raw = inflateSync(Buffer.concat(chunks), { maxOutputLength: size })
  assert.equal(raw.length, size, 'scanline data size')
  const pixels = Buffer.alloc(stride * height)
  for (let y = 0; y < height; y++) {
    const filter = raw[y * (stride + 1)]
    assert.ok(filter <= 4, 'invalid PNG filter')
    for (let x = 0; x < stride; x++) {
      const i = y * stride + x
      const left = x >= channels ? pixels[i - channels] : 0
      const above = y ? pixels[i - stride] : 0
      const corner = y && x >= channels ? pixels[i - stride - channels] : 0
      const predictor = [0, left, above, (left + above) >> 1, paeth(left, above, corner)][filter]
      pixels[i] = raw[i + y + 1] + predictor
    }
  }
  return (x, y) => {
    const i = (y * width + x) * channels
    return [pixels[i], pixels[i + 1], pixels[i + 2], channels === 4 ? pixels[i + 3] : 255]
  }
}

function verify(read) {
  let expectedPixels = 0, coveredPixels = 0, coverageErrors = 0, colorErrors = 0, firstMismatch
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const distance = Math.max(Math.abs(x + 0.5 - width / 2), Math.abs(y + 0.5 - height / 2))
      const inside = distance < radius
      const rgba = read(x, y)
      // No MSAA by default. Compare the silhouette at pixel centers and use
      // a tolerance of two RGB levels away from the boundary. Check alpha everywhere.
      const covered = Math.max(rgba[0], rgba[1], rgba[2]) >= 128
      const expected = inside ? face : background
      const edge = Math.abs(distance - radius) < 1
      const wrongColor = rgba.some((v, c) => c === 3 ? v !== 255 : !edge && Math.abs(v - expected[c]) > 2)
      if (inside) expectedPixels++
      if (covered) coveredPixels++
      if (inside !== covered) coverageErrors++
      if (wrongColor) colorErrors++
      if (inside !== covered || wrongColor) firstMismatch ??= { x, y, inside, rgba }
    }
  }
  return {
    pass: coverageErrors === 0 && colorErrors === 0,
    width, height, radius, expectedPixels, coveredPixels, coverageErrors, colorErrors,
    expectedCenter: face, center: read(300, 200), expectedCorner: background, corner: read(0, 0), firstMismatch,
  }
}

function selfTest() {
  // Independently specified integer limits of the projected face. No render is used as a reference.
  const box = (color, dx = 0) => (x, y) => x >= 239 + dx && x <= 360 + dx && y >= 139 && y <= 260 ? color : background
  const correct = box([128, 128, 255, 255])
  const change = (cx, cy, color) => (x, y) => x === cx && y === cy ? color : correct(x, y)
  const samples = {
    correct, withinTolerance: box([126, 130, 253, 255]),
    blank: () => background, shifted: box(face, 1), swapped: box([255, 128, 128, 255]),
    srgb: box([188, 188, 255, 255]), transparent: () => [0, 0, 0, 0],
    missingEdge: change(239, 200, background), halo: change(361, 200, face),
    alphaOnly: change(239, 200, [128, 128, 255, 0]), badChannel: change(242, 172, [131, 128, 255, 255]),
  }
  for (const [name, sample] of Object.entries(samples)) {
    const result = verify(sample)
    assert.equal(result.expectedPixels, 122 * 122)
    assert.equal(result.pass, name === 'correct' || name === 'withinTolerance', name)
    if (name === 'shifted') assert.equal(result.coverageErrors, 2 * 122)
    if (name === 'missingEdge' || name === 'halo') assert.equal(result.coverageErrors, 1)
    if (name === 'alphaOnly' || name === 'badChannel') assert.equal(result.colorErrors, 1)
  }
  assert.throws(() => decode(Buffer.from('not a PNG')), /PNG signature/)
  assert.throws(() => decode(Buffer.from('89504e470d0a1a0a0000000d49484452', 'hex')), /truncated PNG/)
  console.log(JSON.stringify({ pass: true, tested: [...Object.keys(samples), 'badSignature', 'truncated'] }))
}

try {
  if (process.argv.length !== 3) throw Error('usage: node verify.mjs <picture.png> or --self-test')
  if (process.argv[2] === '--self-test') selfTest()
  else {
    const result = verify(decode(readFileSync(process.argv[2])))
    console.log(JSON.stringify(result))
    if (!result.pass) process.exitCode = 1
  }
} catch (error) {
  console.log(JSON.stringify({ pass: false, error: error.message }))
  process.exitCode = 2
}

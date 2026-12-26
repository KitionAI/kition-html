// The export dialog's limits for a movie of the page: node --test src/movieFields.test.mjs.
import assert from 'node:assert/strict'
import test from 'node:test'
import { movieFields } from './movieFields.ts'

const words = (key, { label, most }) => `${key}: ${label} ${most}`
/** The fields the shared dialog makes from `file.export`'s parameters. */
const MADE = [
  { name: 'duration', label: 'Duration', kind: 'number', min: 1, max: 60_000, step: 1, default: 3000 },
  { name: 'fps', label: 'Fps', kind: 'number', min: 1, max: 60, step: 1, default: 24 },
]
const fields = (pictures, value) => {
  const [duration, fps] = movieFields(pictures, words)({ format: 'mp4', ...value }, undefined, MADE)
  return { duration, fps }
}
/** What the engine takes (movie.rs): no more pictures than the page's movie may have. */
const taken = (pictures, duration, fps) => Math.ceil(duration * fps / 1000) <= pictures

test('a page of one viewport keeps the command\'s own limits', () => {
  const { duration, fps } = fields(1953, {})
  assert.deepEqual([duration, fps], MADE)
})

test('a long page says the longest and the fastest that fit', () => {
  const { duration, fps } = fields(325, {})
  assert.deepEqual([duration.max, duration.default, duration.label], [13_541, 3000, 'movieMost: Duration 13541 ms'])
  assert.deepEqual([fps.max, fps.label], [60, 'Fps'])
  assert.equal(fields(325, { fps: 60 }).duration.max, 5416)
  assert.deepEqual([fields(325, { duration: 10_000 }).fps.max, fields(325, { duration: 10_000 }).fps.label], [32, 'movieMost: Fps 32'])
})

test('every length and rate at its limit is one the engine takes', () => {
  for (const pictures of [143, 325, 1339, 1953]) {
    for (const [duration, fps] of [[1, 60], [3000, 24], [10_000, 25], [60_000, 1], [60_000, 24], [60_000, 60]]) {
      const now = fields(pictures, { duration, fps })
      const length = Math.min(duration, now.duration.max)
      assert.ok(taken(pictures, now.duration.max, fps), `${pictures}: ${now.duration.max} ms at ${fps}`)
      assert.ok(taken(pictures, length, now.fps.max), `${pictures}: ${length} ms at ${now.fps.max}`)
      assert.ok(fps <= now.fps.max, 'the rate chosen stays')
      assert.ok(now.duration.max === 60_000 || !taken(pictures, now.duration.max + 1, fps), 'no longer one fits')
      // The dialog sends a field's default for a number over its limit: here the longest that fits.
      assert.equal(now.duration.default, length)
    }
  }
})

test('a number over the limit becomes the most here, in what the dialog shows and sends', () => {
  const held = (pictures, value) => {
    const kept = { format: 'mp4', ...value }
    movieFields(pictures, words)(kept, undefined, MADE)
    return kept
  }
  assert.deepEqual(held(325, { duration: 60_000, fps: 24 }), { format: 'mp4', duration: 13_541, fps: 24 }, 'kept from a shorter page')
  assert.deepEqual(held(325, { duration: 60_000 }), { format: 'mp4', duration: 13_541 })
  assert.deepEqual(held(20, { duration: 1000, fps: 30 }), { format: 'mp4', duration: 666, fps: 30 }, 'the length gives way to the rate')
  assert.deepEqual(held(325, { duration: 3000, fps: 60 }), { format: 'mp4', duration: 3000, fps: 60 }, 'one that fits stays')
  assert.deepEqual(held(Infinity, { duration: 60_000, fps: 60 }), { format: 'mp4', duration: 60_000, fps: 60 }, 'before the page is measured')
  assert.deepEqual(held(325, {}), { format: 'mp4' }, 'nothing is chosen for the person')
})

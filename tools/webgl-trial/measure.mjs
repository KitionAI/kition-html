// Each sample starts a fresh native process. Keep every PNG and the raw timings.
import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

const [, , backend, directory] = process.argv
const identity = { metal: /ANGLE Metal Renderer/, swiftshader: /SwiftShader/i, system: /framebuffer/ }
if (process.argv.length !== 4 || !['control', ...Object.keys(identity)].includes(backend)) {
  throw Error('usage: node measure.mjs <control|metal|swiftshader|system> <prepared-directory>')
}
const root = resolve(directory)
const binary = join(root, 'target/release/kition-html')
const out = join(root, backend)
mkdirSync(out)
const page = join(root, 'cube.html')
const changed = join(out, 'changed.html')
writeFileSync(changed, Buffer.concat([readFileSync(page), Buffer.of(32)]))
const digest = file => createHash('sha256').update(readFileSync(file)).digest('hex')
const files = ['cube.html', 'kit/Cargo.lock', 'kit/apps/kition-html/src/main.rs']
if (backend !== 'control') {
  files.push('driver/Cargo.toml', 'driver/src/lib.rs', 'driver/src/angle.rs', 'driver/src/system.rs',
    ...['Cargo.toml', 'src/context.js', 'src/runtime.rs', 'src/canvas.rs'].map(f => 'kit/vendor/blitz-vibey-script/' + f))
}
const inputs = Object.fromEntries(files.map(file => [file, digest(join(root, file))]))
const report = { backend, executableBytes: statSync(binary).size, inputs, samples: [] }
const env = { ...process.env, M0_BACKEND: backend }
delete env.GL_TRACE

function render(input, name, expectedFailure) {
  const output = join(out, name + '.png')
  const start = performance.now()
  const run = spawnSync(binary, ['render', input, '--width', '600', '--height', '400', '--output', output],
    { timeout: 60_000, env, encoding: 'utf8' })
  const ms = +(performance.now() - start).toFixed(2)
  if (run.error) throw run.error
  const log = run.stderr + run.stdout
  if (expectedFailure) {
    if (run.status !== 1 || existsSync(output) || !log.includes(expectedFailure)) {
      throw Error('Expected a refusal with no PNG. ' + log)
    }
    return { ms, error: expectedFailure }
  }
  const lines = run.stderr.trim().split('\n')
  const renderer = lines.find(line => identity[backend].test(line))
  if (run.status !== 0 || !renderer || JSON.parse(run.stdout).diagnostics.length !== 0) {
    throw Error('Unexpected renderer, diagnostics or process status. ' + log)
  }
  const check = spawnSync(process.execPath, [join(import.meta.dirname, 'verify.mjs'), output], { encoding: 'utf8' })
  if (check.error) throw check.error
  if (check.status !== 0) throw Error(check.stdout + check.stderr)
  const sha256 = digest(output)
  return { ms, renderer, sha256, pixels: JSON.parse(check.stdout) }
}

render(changed, 'guard', 'only the 600 by 400 cube fixture')
for (const i of [1, 2, 3]) {
  const error = backend === 'control' ? 'Error creating WebGL context' : null
  report.samples.push(render(page, 'cube-' + i, error))
}
if (new Set(report.samples.map(sample => sample.sha256)).size !== 1) throw Error('PNG bytes changed across runs')
writeFileSync(join(out, 'result.json'), JSON.stringify(report, null, 2) + '\n')
console.log(JSON.stringify(report))

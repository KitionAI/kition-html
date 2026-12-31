// Node 24. Use a clean temporary npm prefix outside the repository.
// npm install --prefix "$prefix" --ignore-scripts three@0.186.0 esbuild@0.25.12
import { createHash } from 'node:crypto'
import { readFileSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { join, resolve } from 'node:path'

function fixture(root) {
  const modules = join(root, 'node_modules')
  for (const [name, version] of Object.entries({ three: '0.186.0', esbuild: '0.25.12' })) {
    const pkg = JSON.parse(readFileSync(join(modules, name, 'package.json'), 'utf8'))
    if (pkg.name !== name || pkg.version !== version) throw Error('Expected ' + name + '@' + version)
  }

  // Resolve three in the temporary installation. The entry is always our own file.
  const { buildSync } = createRequire(import.meta.url)(join(modules, 'esbuild'))
  const contents = readFileSync(new URL('./cube.js', import.meta.url), 'utf8')
  const { outputFiles } = buildSync({
    absWorkingDir: root,
    stdin: { contents, sourcefile: 'cube.js', resolveDir: root },
    bundle: true, minify: true, format: 'iife', target: 'es2020', write: false,
  })
  const js = outputFiles[0].text
  const sha256 = value => createHash('sha256').update(value).digest('hex')
  if (sha256(js) !== '8a7193bccbbcfda41003037111a463be3baffedfb03fdee5ecf9b7443c842c26') {
    throw Error('Unexpected JavaScript bundle for the WebGL trial')
  }
  const page = '<!doctype html><meta charset="utf-8"><style>body {margin:0}</style>' +
    '<canvas width="600" height="400"></canvas><script>' + js + '</script>'
  const digest = sha256(page)
  if (digest !== '1cfd9ff20a0da59a27b4716fdcbd03f54cfcd21e2cae6e19722065eea5d7c8ac') {
    throw Error('Unexpected HTML for the WebGL trial')
  }
  return { page, digest }
}

try {
  const [, , prefix, output] = process.argv
  if (process.argv.length !== 4) throw Error('usage: node fixture.mjs <npm-prefix> <output.html>')
  const { page, digest } = fixture(resolve(prefix))
  writeFileSync(output, page, { flag: 'wx' })
  console.log(JSON.stringify({ output, bytes: Buffer.byteLength(page), sha256: digest }))
} catch (error) {
  console.error(error.message)
  process.exitCode = 2
}

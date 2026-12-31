// Instrument a clean, disposable copy. Never add a WebGL feature to the shipping kit.
import { execFileSync } from 'node:child_process'
import { appendFileSync, copyFileSync, mkdirSync, readFileSync, unlinkSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

const [, , backend, prefix, destination] = process.argv
if (process.argv.length !== 5 || !['control', 'angle', 'system'].includes(backend)) {
  throw Error('usage: node prepare.mjs <control|angle|system> <npm-prefix> <new-directory>')
}
const root = resolve(import.meta.dirname, '../..')
const out = resolve(destination)
mkdirSync(out, { mode: 0o700 })
const repo = join(out, 'kit')
mkdirSync(repo)
const fixture = join(out, 'cube.html')
execFileSync(process.execPath, [join(import.meta.dirname, 'fixture.mjs'), prefix, fixture], { stdio: 'inherit' })

// Use only committed kit sources. Keep the original workspace and lockfile untouched.
const git = (...args) => execFileSync('git', args, { cwd: root, encoding: 'utf8' })
const archive = join(out, 'kit.tar')
git('archive', '--format=tar', '--output=' + archive, 'HEAD')
execFileSync('tar', ['-xf', archive, '-C', repo])
unlinkSync(archive)
const script = join(repo, 'vendor/blitz-vibey-script')
function replace(file, marker, value) {
  const source = readFileSync(file, 'utf8')
  const parts = source.split(marker)
  if (parts.length !== 2) throw Error('Review the instrumentation for ' + file)
  writeFileSync(file, parts.join(value))
}

// Identical restrictions in all builds, including the size and timing control.
const cli = join(repo, 'apps/kition-html/src/main.rs')
copyFileSync(fixture, join(repo, 'apps/kition-html/src/cube.html'))
replace(cli, 'return headless();', 'return ExitCode::FAILURE;')
replace(cli, 'fn headless() -> ExitCode {', '#[cfg(any())]\nfn headless() -> ExitCode {')
replace(cli, '    let mut resources = Resources::new();', `    if html.as_bytes() != include_bytes!("cube.html") || input.assets.is_some()
        || input.width != 600 || input.height != 400 || input.scale != 1.0 {
        return Err("This trial accepts only the 600 by 400 cube fixture.".into());
    }
    let mut resources = Resources::new();`)
replace(cli, '            let bytes = rendered.png()?;', `            if !rendered.diagnostics.is_empty() {
                return Err(rendered.diagnostics.join(" / "));
            }
            let bytes = rendered.png()?;`)

if (backend !== 'control') {
  const driver = join(out, 'driver')
  mkdirSync(join(driver, 'src'), { recursive: true })
  for (const file of ['Cargo.toml', 'src/lib.rs', 'src/angle.rs', 'src/system.rs']) {
    copyFileSync(join(import.meta.dirname, 'driver', file), join(driver, file))
  }
  appendFileSync(join(script, 'Cargo.toml'),
    '\n[dependencies.cube-trial]\npath = "../../../driver"\nfeatures = ["' + backend + '"]\n')
  copyFileSync(join(import.meta.dirname, 'context.js'), join(script, 'src/context.js'))
  const canvas = '    runtime.eval_internal(include_str!("canvas.js"), "<blitz-canvas>");'
  replace(join(script, 'src/runtime.rs'), canvas, canvas +
    '\n        runtime.eval_internal(include_str!("context.js"), "<cube-trial>");')
  const image = '    let source = if op == "drawImage" {'
  replace(join(script, 'src/canvas.rs'), image, `    if op == "gl" {
        let (reply, bitmap) = cube_trial::command(&request, width, height).map_err(|e| error(&e))?;
        if let Some(rgba) = bitmap {
            let mut doc = ctx.doc.borrow_mut();
            let node = doc.get_node_mut(id).ok_or_else(|| error("Missing canvas"))?;
            let element = node.element_data_mut().ok_or_else(|| error("Expected canvas element"))?;
            element.canvas_bitmap = Some(RasterImageData::new(width, height, Arc::new(rgba)));
            node.mark_ancestors_dirty();
        }
        return Ok(js_str(&reply.to_string()));
    }
` + image)
}
console.log(JSON.stringify({ revision: git('rev-parse', 'HEAD').trim(), backend, repo }))

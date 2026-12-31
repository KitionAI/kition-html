// Reproduce the workloads in KitionAI/kition-html#1 with local, optional dependencies.
// Run after the web engine build. See docs/features/javascript.md for setup.
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {createRequire} from 'node:module';
import {resolve} from 'node:path';
import init, {HtmlDocument} from '../engine/kition_html_kit.js';

assert.ok(process.argv[2], 'Pass the directory containing the workload dependencies');
const resolveDir = resolve(process.argv[2]);
const {build} = createRequire(resolve(resolveDir, 'package.json'))('esbuild');
await init({module_or_path: await readFile(new URL('../engine/kition_html_kit_bg.wasm', import.meta.url))});
const lock = JSON.parse(await readFile(new URL('../resources.lock.json', import.meta.url), 'utf8'));
for (const {path, sha256} of lock.files.filter(file => file.path.endsWith('.ttf'))) {
  const font = new URL(`../web/public/resources/fonts/${sha256}.ttf`, import.meta.url);
  assert.ok(HtmlDocument.addPackageResource(path, await readFile(font)), path);
}

const script = `
import * as THREE from 'three';
const scene = new THREE.Scene();
const material = new THREE.MeshNormalMaterial();
const geometry = new THREE.BoxGeometry();
const counter = document.getElementById('counter');
for (let i = 0; i < COUNT; i++) {
  const mesh = new THREE.Mesh(geometry, material);
  mesh.position.x = i;
  scene.add(mesh);
}
let ticks = 0;
function tick(t) {
  for (let i = 0; i < scene.children.length; i++) {
    scene.children[i].rotation.y += 0.01;
  }
  if (MATRIX) scene.updateMatrixWorld();
  counter.textContent = 'frames=' + (++ticks) + ' ms=' + t;
  if (t < 3000) requestAnimationFrame(tick);
}
requestAnimationFrame(tick);
`;

async function exercise(count, matrices, failure) {
  const {outputFiles} = await build({
    stdin: {contents: script, resolveDir}, bundle: true, write: false, format: 'iife', target: 'es2020',
    minify: true, define: {COUNT: String(count), MATRIX: String(matrices)},
  });
  const js = outputFiles[0].text;
  assert.doesNotMatch(js, /<\/script/i);
  const html = `<!doctype html><meta charset="utf-8"><style>body {margin:0}</style><div id="counter">frames=0 ms=0</div><script>${js}</script>`;
  const doc = HtmlDocument.open('meshes.html', new TextEncoder().encode(html));
  try {
    doc.setViewport(240, 64, false);
    const movie = () => doc.execute('file.export', '{"format":"mp4","duration":3000,"fps":24}');
    if (failure) {
      assert.throws(movie, failure);
    } else {
      const result = JSON.parse(movie());
      assert.equal(result.mime, 'video/mp4');
      assert.equal(Buffer.from(result.data, 'base64').toString('ascii', 4, 8), 'ftyp');
    }
    console.log(`Passed for ${count} meshes ${matrices ? 'with' : 'without'} world matrix updates`);
  } finally {
    doc.free();
  }
}

await exercise(20, true);
await exercise(200, true, /MP4 at 625 ms.*page time 592 ms.*instruction budget was exhausted/);
await exercise(200, false, /MP4 at 2542 ms.*page time 2528 ms.*instruction budget was exhausted/);

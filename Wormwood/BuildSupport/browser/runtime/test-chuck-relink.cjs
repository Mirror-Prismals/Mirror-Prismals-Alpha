// Compare two standalone ChucK builds in a real browser worker. The second
// build's isolated libsndfile fixture halves samples in sf_readf_float.
const assert = require('node:assert/strict');
const {createHash} = require('node:crypto');
const {readFileSync} = require('node:fs');
const {resolve} = require('node:path');
const {chromium} = require('playwright');

const [baselineDir, replacementDir] = process.argv.slice(2);
assert(baselineDir && replacementDir, 'Provide the baseline and replacement module directories.');

const fixtures = new Map();
const loader = readFileSync(resolve(baselineDir, 'chuck.mjs'));
for (const [label, dir] of [['baseline', baselineDir], ['replacement', replacementDir]]) {
  // Reuse the exact baseline loader to exercise replacement of only the WASM.
  fixtures.set('/' + label + '/chuck.mjs', loader);
  fixtures.set('/' + label + '/chuck.wasm', readFileSync(resolve(dir, 'chuck.wasm')));
}

const worker = `
import createChuck from './chuck.mjs';
self.onmessage = async () => {
  const module = await createChuck();
  const pointers = [];
  function alloc(size) {
    const ptr = module._malloc(size);
    if (!ptr) throw Error('Allocation failed');
    pointers.push(ptr);
    return ptr;
  }
  function string(value) {
    const size = module.lengthBytesUTF8(value) + 1;
    const ptr = alloc(size);
    module.stringToUTF8(value, ptr, size);
    return ptr;
  }

  const frames = 1024;
  const wave = new Uint8Array(44 + frames * 2);
  const header = new DataView(wave.buffer);
  for (const [offset, name] of [[0, 'RIFF'], [8, 'WAVE'], [12, 'fmt '], [36, 'data']]) {
    wave.set(new TextEncoder().encode(name), offset);
  }
  header.setUint32(4, wave.length - 8, true);
  header.setUint32(16, 16, true);
  header.setUint16(20, 1, true);
  header.setUint16(22, 1, true);
  header.setUint32(24, 48000, true);
  header.setUint32(28, 96000, true);
  header.setUint16(32, 2, true);
  header.setUint16(34, 16, true);
  header.setUint32(40, frames * 2, true);
  for (let i = 0; i < frames; i++) {
    header.setInt16(44 + i * 2, i % 8 < 4 ? 8192 : -8192, true);
  }
  module.FS.writeFile('/fixture.wav', wave);
  module.FS.writeFile('/fixture.ck',
    'SndBuf audio => dac.chan(0); "/fixture.wav" => audio.read; 1024::samp => now;');

  const error = alloc(512);
  module.HEAPU8.fill(0, error, error + 512);
  const vm = module._mirror_chuck_open(48000, error, 512);
  try {
    if (!vm) throw Error(module.UTF8ToString(error));
    const shred = module._mirror_chuck_compile(vm, string('/fixture.ck'), string(''), error, 512);
    if (!shred) throw Error(module.UTF8ToString(error));
    const block = 128;
    const channels = 18;
    const output = alloc(block * channels * 4);
    const samples = [];
    for (let offset = 0; offset < frames; offset += block) {
      if (!module._mirror_chuck_run(vm, output, block)) throw Error('Failed to render ChucK block');
      for (let i = 0; i < block; i++) samples.push(module.HEAPF32[output / 4 + i * channels]);
    }
    self.postMessage({samples});
  } finally {
    if (vm) module._mirror_chuck_close(vm);
    for (const ptr of pointers) module._free(ptr);
  }
};
`;

async function main() {
  const launch = {headless: true};
  if (process.env.MIRROR_CHROME_PATH) launch.executablePath = process.env.MIRROR_CHROME_PATH;
  const browser = await chromium.launch(launch);
  try {
    const page = await browser.newPage();
    await page.route('**/*', async route => {
      const url = new URL(route.request().url());
      if (url.origin !== 'http://localhost') return route.abort();
      if (url.pathname === '/') {
        return route.fulfill({contentType: 'text/html', body: '<title>Local ChucK replacement check</title>'});
      }
      if (url.pathname === '/baseline/check.mjs' || url.pathname === '/replacement/check.mjs') {
        return route.fulfill({contentType: 'text/javascript', body: worker});
      }
      const body = fixtures.get(url.pathname);
      if (!body) return route.abort();
      const contentType = url.pathname.endsWith('.wasm') ? 'application/wasm' : 'text/javascript';
      return route.fulfill({contentType, body});
    });
    await page.goto('http://localhost/');
    const [baseline, replacement] = await page.evaluate(async () =>
      Promise.all(['baseline', 'replacement'].map(label => new Promise((resolve, reject) => {
        const worker = new Worker('/' + label + '/check.mjs', { type: 'module' });
        const timer = setTimeout(() => finish(reject, Error(label + ' worker timed out')), 10000);
        function finish(callback, value) {
          clearTimeout(timer);
          worker.terminate();
          callback(value);
        }
        worker.onmessage = event => finish(resolve, event.data.samples);
        worker.onerror = event => finish(reject, Error(event.message || label + ' worker failed'));
        worker.postMessage(null);
      }))));
    assert.equal(baseline.length, 1024);
    assert.equal(replacement.length, baseline.length);
    const peak = samples => Math.max(...samples.map(Math.abs));
    const baselinePeak = peak(baseline);
    const replacementPeak = peak(replacement);
    assert.equal(baselinePeak, 0.25, 'Baseline WAV must be decoded and rendered.');
    assert.equal(replacementPeak, 0.125, 'Replacement WAV must use the modified library.');
    const maxDifference = Math.max(...baseline.map((sample, i) => Math.abs(sample * 0.5 - replacement[i])));
    assert.equal(maxDifference, 0, 'Replacement must produce exactly half the sample values.');
    const sha256 = label => createHash('sha256').update(fixtures.get('/' + label + '/chuck.wasm')).digest('hex');
    const baselineSha256 = sha256('baseline');
    const replacementSha256 = sha256('replacement');
    assert.notEqual(baselineSha256, replacementSha256);
    console.log(JSON.stringify({browser: browser.version(), frames: baseline.length, baselinePeak, replacementPeak,
      maxDifference, baselineSha256, replacementSha256, loaderSha256: createHash('sha256').update(loader).digest('hex')}, null, 2));
  } finally {
    await browser.close();
  }
}

main().catch(error => {
  console.error(error.message);
  process.exitCode = 1;
});

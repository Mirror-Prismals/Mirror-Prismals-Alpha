// Compare continuous WebCodecs Opus against Mirror's per-request codec.
// A fixed synthetic stereo fixture keeps this check independent of projects and network.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require('../browser/runtime/node_modules/playwright');

const root = path.resolve(__dirname, '../..');
const codecSource = fs.readFileSync(path.join(root, 'Platform/Browser/RemoteAudioCodec.mjs'), 'utf8');

async function measure(page) {
  return page.evaluate(async () => {
    const { encodeRemoteAudio, decodeRemoteAudio, AUDIO_STREAM_QUALITIES } = await import('/codec.mjs');
    const rate = 48000;
    const blockFrames = 1024;
    const blocks = 96;
    const frames = blocks * blockFrames;
    const audio = Array.from({ length: frames }, (_, frame) => {
      const time = frame / rate;
      const beat = time % 0.271;
      const onset = Math.min(1, beat * 3000);
      return [
        0.16 * Math.sin(2 * Math.PI * 437 * time) + 0.10 * onset * Math.exp(-35 * beat) * Math.sin(2 * Math.PI * 1123 * time),
        0.13 * Math.sin(2 * Math.PI * 611 * time) + 0.08 * onset * Math.exp(-31 * beat) * Math.sin(2 * Math.PI * 1619 * time),
      ];
    });

    function metrics(result) {
      if (result.length !== frames) throw Error('Incomplete decoded fixture');
      let signal = 0;
      let error = 0;
      let boundaryError = 0;
      let interiorError = 0;
      for (let i = 0; i < frames; i++) {
        for (let channel = 0; channel < 2; channel++) {
          const sample = result[i][channel];
          if (!Number.isFinite(sample)) throw Error('Nonfinite decoded sample');
          signal += audio[i][channel] ** 2;
          const residual = sample - audio[i][channel];
          error += residual ** 2;
          if (i) {
            const previous = result[i - 1][channel] - audio[i - 1][channel];
            const jump = (residual - previous) ** 2;
            if (i % blockFrames === 0) boundaryError += jump;
            else interiorError += jump;
          }
        }
      }
      return {
        snrDb: 10 * Math.log10(signal / error),
        boundaryJumpRms: Math.sqrt(boundaryError / ((blocks - 1) * 2)),
        interiorJumpRms: Math.sqrt(interiorError / ((frames - blocks) * 2)),
      };
    }

    function alignment(skip, packetFrames) {
      let maxFutureFrames = 0;
      let maxFutureEngineBlocks = 0;
      let blocksNeedingTwoFutureBlocks = 0;
      for (let block = 1; block <= blocks; block++) {
        const end = block * blockFrames;
        const needed = Math.ceil((end + skip) / packetFrames) * packetFrames;
        const futureBlocks = Math.ceil(needed / blockFrames) - block;
        maxFutureFrames = Math.max(maxFutureFrames, needed - end);
        maxFutureEngineBlocks = Math.max(maxFutureEngineBlocks, futureBlocks);
        if (futureBlocks === 2) blocksNeedingTwoFutureBlocks++;
      }
      return { maxFutureFrames, maxFutureEngineBlocks, blocksNeedingTwoFutureBlocks };
    }

    async function flush(codec) {
      let timer;
      try {
        await Promise.race([
          codec.flush(),
          new Promise((_, reject) => {
            timer = setTimeout(() => reject(Error('Codec flush timed out')), 2000);
          }),
        ]);
      } finally {
        clearTimeout(timer);
      }
    }

    async function continuous(bitrate, packetFrames) {
      const packetDuration = packetFrames * 1e6 / rate;
      const packets = [];
      let skip;
      let failure;
      const fail = error => { failure = error; };
      const encoder = new AudioEncoder({
        error: fail,
        output(chunk, metadata) {
          packets.push(chunk);
          const description = metadata.decoderConfig?.description;
          if (description) {
            const header = new Uint8Array(description);
            if (header.length < 19 || String.fromCharCode(...header.subarray(0, 8)) !== 'OpusHead') {
              fail(Error('Missing Opus identification header'));
              return;
            }
            const currentSkip = header[10] | (header[11] << 8);
            if (skip !== undefined && currentSkip !== skip) fail(Error('Opus delay changed'));
            skip = currentSkip;
          }
        },
      });
      const result = [];
      const decoder = new AudioDecoder({
        error: fail,
        output(data) {
          try {
            if (data.numberOfChannels !== 2 || data.sampleRate !== rate || data.numberOfFrames !== packetFrames) {
              fail(Error('Unexpected decoded packet shape'));
              return;
            }
            const left = new Float32Array(packetFrames);
            const right = new Float32Array(packetFrames);
            data.copyTo(left, { planeIndex: 0, format: 'f32-planar' });
            data.copyTo(right, { planeIndex: 1, format: 'f32-planar' });
            for (let i = 0; i < packetFrames; i++) result.push([left[i], right[i]]);
          } finally {
            data.close();
          }
        },
      });
      try {
        const config = {
          codec: 'opus', sampleRate: rate, numberOfChannels: 2, bitrate,
          opus: { format: 'opus', frameDuration: packetDuration, application: 'audio', signal: 'music' },
        };
        if (!(await AudioEncoder.isConfigSupported(config)).supported) return { supported: false, packetFrames };
        encoder.configure(config);
        // Decode raw packets and trim the signaled delay exactly once.
        decoder.configure({ codec: 'opus', sampleRate: rate, numberOfChannels: 2 });
        let consumed = 0;
        let firstPacketAfterFrames;
        let sentPackets = 0;
        async function consumePackets(target) {
          const deadline = performance.now() + 2000;
          while (packets.length < target && !failure && performance.now() < deadline) {
            await new Promise(resolve => setTimeout(resolve, 1));
          }
          if (failure) throw failure;
          if (packets.length < target) throw Error('Encoder did not emit full packets before flush');
          if (packets.length && firstPacketAfterFrames === undefined) firstPacketAfterFrames = consumed;
          while (sentPackets < packets.length) {
            const original = packets[sentPackets];
            const bytes = new Uint8Array(original.byteLength);
            original.copyTo(bytes);
            decoder.decode(new EncodedAudioChunk({
              type: 'key', timestamp: sentPackets * packetDuration, duration: packetDuration, data: bytes,
            }));
            sentPackets++;
          }
        }
        for (let offset = 0; offset < frames; offset += blockFrames) {
          const input = new AudioData({
            format: 'f32', sampleRate: rate, numberOfChannels: 2,
            numberOfFrames: blockFrames, timestamp: Math.round(offset * 1e6 / rate),
            data: new Float32Array(audio.slice(offset, offset + blockFrames).flat()),
          });
          try {
            encoder.encode(input);
          } finally {
            input.close();
          }
          consumed += blockFrames;
          await consumePackets(Math.floor(consumed / packetFrames));
        }
        const packetsBeforeFlush = sentPackets;
        await flush(encoder);
        await consumePackets(packets.length);
        await flush(decoder);
        if (failure) throw failure;
        if (!Number.isInteger(skip) || skip < 0 || result.length < frames + skip) {
          throw Error('Missing priming or end-of-stream samples');
        }
        const payloadBytes = packets.reduce((total, chunk) => total + chunk.byteLength, 0);
        return {
          supported: true, packetFrames, packets: packets.length, packetsBeforeFlush, firstPacketAfterFrames,
          skip, payloadBytes, ...alignment(skip, packetFrames), ...metrics(result.slice(skip, skip + frames)),
        };
      } finally {
        if (encoder.state !== 'closed') encoder.close();
        if (decoder.state !== 'closed') decoder.close();
      }
    }

    const results = [];
    for (const { id, codec, bitrate } of AUDIO_STREAM_QUALITIES) {
      if (codec !== 'opus') continue;
      let independentBytes = 0;
      const independent = [];
      for (let offset = 0; offset < frames; offset += blockFrames) {
        const encoded = await encodeRemoteAudio(audio.slice(offset, offset + blockFrames), id);
        independentBytes += encoded.packets.reduce((total, packet) => total + atob(packet).length, 0);
        independent.push(...await decodeRemoteAudio(encoded));
      }
      const modes = [];
      for (const packetFrames of [960, 480, 240]) {
        modes.push(await continuous(bitrate, packetFrames));
      }
      results.push({ id, independent: { payloadBytes: independentBytes, ...metrics(independent) }, continuous: modes });
    }
    return { frames, rate, blockFrames, rawBytes: frames * 2 * 4, results };
  });
}

async function main() {
  const browser = await chromium.launch({
    executablePath: '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', headless: true,
  });
  try {
    const page = await browser.newPage();
    await page.route('http://localhost/**', route => {
      const module = route.request().url().endsWith('.mjs');
      return route.fulfill({
        contentType: module ? 'text/javascript' : 'text/html',
        body: module ? codecSource : '<!doctype html><title>Continuous Opus check</title>',
      });
    });
    await page.goto('http://localhost/');
    const report = { browser: browser.version(), ...await measure(page) };
    assert.equal(report.results.length, 2);
    for (const quality of report.results) {
      const standard = quality.continuous.find(mode => mode.packetFrames === 960);
      assert(standard?.supported);
      assert(standard.packetsBeforeFlush > 0, 'Streaming must produce packets before flush');
      assert(standard.payloadBytes < quality.independent.payloadBytes);
      assert(standard.snrDb > 20, 'Decoded signal must remain sample-aligned');
      assert(standard.boundaryJumpRms < quality.independent.boundaryJumpRms);
    }
    const out = path.join(root, 'output/session-host/continuous-opus-check.json');
    fs.mkdirSync(path.dirname(out), { recursive: true });
    fs.writeFileSync(out, JSON.stringify(report, null, 2) + '\n');
    console.log(JSON.stringify(report, null, 2));
  } finally {
    await browser.close();
  }
}

main().catch(error => {
  console.error(error);
  process.exitCode = 1;
});

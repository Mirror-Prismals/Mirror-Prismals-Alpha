// Served in place of PluginStream.mjs by the disposable listening harness.
const SAMPLE_RATE = 48000;
const CODEC_FRAMES = 1920;
const CODE_BYTES = 20;
const MAX_BLOCK_FRAMES = 2048;
const MAX_BATCH_FRAMES = 4096;
const MAX_BATCH_BLOCKS = 4;

function midiOnlyBlock(block) {
 if (block?.sample_rate !== SAMPLE_RATE ||
     !Array.isArray(block.audio) || block.audio.length < 1 || block.audio.length > MAX_BLOCK_FRAMES ||
     !block.audio.every(frame => Array.isArray(frame) && frame.length === 2 && frame[0] === 0 && frame[1] === 0) ||
     typeof block.track !== 'string' || !block.track ||
     !Number.isSafeInteger(block.generation) || block.generation < 1 ||
     !Number.isSafeInteger(block.sequence) || block.sequence < 0) {
  throw Error('The SpectroStream listening test accepts a single 48 kHz MIDI instrument.');
 }
 const { audio, ...metadata } = block;
 return { ...metadata, spectro_frames: audio.length };
}

export function createPluginStream({ send }) {
 const pending = new Float32Array(2 * (MAX_BATCH_FRAMES + 2 * CODEC_FRAMES));
 const stats = { tokenFrames: 0, payloadBytes: 0, decodedFrames: 0, returnedFrames: 0, generations: 0, peak: 0 };
 globalThis.mirrorSpectrostream = stats;

 let pendingSamples = 0;
 let track;
 let generation;
 let nextSequence = 0;
 let busy = false;

 return async (path, body) => {
  if (path !== 'plugin-process') return send(path, body);
  if (busy) throw Error('The listening test allows one synth request at a time.');
  busy = true;
  try {
   const batch = Object.hasOwn(body, 'blocks');
   const blocks = batch ? body.blocks : [body];
   if (!Array.isArray(blocks) || blocks.length < 1 || blocks.length > MAX_BATCH_BLOCKS) {
    throw Error('Invalid listening test batch.');
   }
   const requests = blocks.map(midiOnlyBlock);
   const first = requests[0];
   const reset = first.generation !== generation;
   let sequence = reset ? 0 : nextSequence;
   for (const request of requests) {
    if (request.track !== first.track || request.generation !== first.generation || request.sequence !== sequence) {
     throw Error('Discontinuous SpectroStream request.');
    }
    sequence += request.spectro_frames;
   }
   const pcmFrames = sequence - first.sequence;
   if (pcmFrames > MAX_BATCH_FRAMES || (track !== undefined && track !== first.track)) {
    throw Error('SpectroStream listening test stream limit exceeded.');
   }

   const result = await send(path, batch ? { ...body, blocks: requests } : first);
   if (result?.ok === false) return result;
   const replies = batch ? result?.blocks : [result];
   if (result?.ok !== true || !Array.isArray(replies) || replies.length !== requests.length ||
       replies.some((reply, index) => {
        const request = requests[index];
        return reply?.ok !== true || Object.hasOwn(reply, 'audio') ||
         reply.track !== request.track || reply.generation !== request.generation ||
         reply.sample_rate !== SAMPLE_RATE || reply.sequence !== request.sequence;
       })) {
    throw Error('Invalid desktop synth reply.');
   }
   const { spectrostream, ...metadata } = result;
   const tokenFrames = Math.floor(sequence / CODEC_FRAMES) - Math.floor(first.sequence / CODEC_FRAMES);
   if (spectrostream?.generation !== first.generation || spectrostream.sequence !== first.sequence ||
       spectrostream.pcmFrames !== pcmFrames || !Array.isArray(spectrostream.frames) ||
       spectrostream.frames.length !== tokenFrames ||
       !spectrostream.frames.every(frame => typeof frame === 'string' && /^[A-Za-z0-9+/]{27}=$/.test(frame))) {
    throw Error('Invalid SpectroStream frame or clock.');
   }

   if (reset) {
    track = first.track;
    generation = first.generation;
    // One codec block bridges the mismatch between DAW and codec frames.
    pendingSamples = CODEC_FRAMES * 2;
    pending.fill(0, 0, pendingSamples);
    stats.generations++;
   }
   if (tokenFrames > 0) {
    const response = await fetch('/spectrostream-test/decode', {
     method: 'POST',
     headers: { 'Content-Type': 'application/json' },
     body: JSON.stringify(spectrostream),
    });
    if (!response.ok || response.headers.get('Content-Type')?.split(';')[0] !== 'application/octet-stream') {
     throw Error('SpectroStream decoding failed.');
    }
    const decoded = new DataView(await response.arrayBuffer());
    const decodedFrames = tokenFrames * CODEC_FRAMES;
    if (decoded.byteLength !== decodedFrames * 8 || pendingSamples + 2 * decodedFrames > pending.length) {
     throw Error('Invalid decoded SpectroStream length.');
    }
    for (let offset = 0; offset < decoded.byteLength; offset += 4) {
     const sample = decoded.getFloat32(offset, true);
     if (!Number.isFinite(sample)) throw Error('Nonfinite SpectroStream sample.');
     pending[pendingSamples++] = sample;
     stats.peak = Math.max(stats.peak, Math.abs(sample));
    }
    stats.tokenFrames += tokenFrames;
    stats.payloadBytes += tokenFrames * CODE_BYTES;
    stats.decodedFrames += decodedFrames;
   }
   if (pendingSamples < pcmFrames * 2) throw Error('Incomplete SpectroStream playback buffer.');
   let read = 0;
   const restored = replies.map((reply, index) => ({
    ...(batch ? reply : metadata),
    audio: Array.from({ length: requests[index].spectro_frames }, () => [pending[read++], pending[read++]]),
   }));
   pending.copyWithin(0, read, pendingSamples);
   pendingSamples -= read;
   stats.returnedFrames += pcmFrames;
   nextSequence = sequence;
   return batch ? { ...metadata, blocks: restored } : restored[0];
  } finally {
   busy = false;
  }
 };
}

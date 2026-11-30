import {contiguousPluginBlocks, MAX_PLUGIN_BATCH_BLOCKS, MAX_PLUGIN_BATCH_FRAMES} from './RemotePlugin.mjs';

// A positive submit result is a ticket, zero means capacity pressure, and
// -1 rejects the packet. Poll returns zero while pending, a positive byte
// count when it consumes a reply, or -1 for an unavailable reply.
export function createPluginQueue(process, {processMany, canBatch=()=>false,capacity=8}={}) {
 if(![8,24,48].includes(capacity))throw Error('Invalid plug-in queue capacity');
 const entries = new Map();
 const busyTracks = new Map();
 const encode = new TextEncoder();
 const measure = globalThis.mirrorPluginTiming;
 let next = 1;
 let closed = false;

 function waiting(track) {
  const group = [];
  const batch = typeof processMany === 'function' && canBatch();
  let frames = 0;
  for (const job of entries) {
   const [, entry] = job;
   if (entry.track !== track || entry.reply !== null) continue;
   const packet = entry.packet;
   const count = Array.isArray(packet.audio) ? packet.audio.length : 0;
   if (group.length > 0) {
    const previous = group.at(-1)[1].packet;
    if (!count || count > 2048 || frames + count > MAX_PLUGIN_BATCH_FRAMES ||
        !contiguousPluginBlocks(previous, packet)) break;
   }
   group.push(job);
   frames += count;
   if (!batch || !count || count > 2048 || group.length >= MAX_PLUGIN_BATCH_BLOCKS) break;
  }
  return group;
 }

 function startNext(track) {
  if (busyTracks.has(track)) return;
  const settled = Promise.resolve().then(async () => {
   try {
    while (!closed) {
     const group = waiting(track);
     if (group.length === 0) break;
     const packets = group.map(([, entry]) => {
      if (measure) measure("browserQueueWait", performance.now() - entry.queuedAt);
      entry.running = true;
      const packet = entry.packet;
      entry.packet = null;
      return packet;
     });
     try {
      const replies = group.length === 1 ? [await process(packets[0])] : await processMany(packets);
      if (!Array.isArray(replies) || replies.length !== group.length) throw Error('Invalid queued plug-in results');
      for (const [index, [, entry]] of group.entries()) {
       if (!entry.discarded) {
        const reply = encode.encode(JSON.stringify(replies[index]));
        if (measure) entry.readyAt = performance.now();
        entry.reply = reply.length > 0 && reply.length <= 256 * 1024 ? reply : false;
       }
      }
     } catch {
      for (const [, entry] of group) entry.reply = false;
     } finally {
      for (const [id, entry] of group) {
       entry.running = false;
       if (entry.discarded) entries.delete(id);
      }
     }
    }
   } finally {
    busyTracks.delete(track);
   }
  });
  busyTracks.set(track, settled);
 }

 function discard(id) {
  const entry = entries.get(id);
  if (!entry) return;
  // Processing may already have advanced native DSP state. Keep this slot
  // and track occupied until the promise settles, even after a reset.
  if (entry.running) entry.discarded = true;
  else entries.delete(id);
 }

 function reset() {
  for (const id of entries.keys()) discard(id);
 }

 return {
  submit(packet) {
   const track = packet?.track;
   if (closed || typeof track !== 'string' || !track || track.length > 128 || next > 0x7fffffff) return -1;
   if (entries.size >= capacity || (busyTracks.size >= 8 && !busyTracks.has(track))) return 0;
   const id = next++;
   entries.set(id, { track, packet, reply: null, running: false, discarded: false });
   if (measure) entries.get(id).queuedAt = performance.now();
   startNext(track);
   return id;
  },
  poll(id, shared) {
   const entry = entries.get(id);
   if (!entry || entry.discarded) return -1;
   if (entry.reply === null) return 0;
   entries.delete(id);
   if (!entry.reply || entry.reply.length > shared.length) return -1;
   if (measure) measure("browserReplyPickup", performance.now() - entry.readyAt);
   shared.set(entry.reply);
   return entry.reply.length;
  },
  discard,
  reset,
  async waitForIdle() {
   while (busyTracks.size > 0) await Promise.all(busyTracks.values());
  },
  close() {
   closed = true;
   reset();
  },
 };
}

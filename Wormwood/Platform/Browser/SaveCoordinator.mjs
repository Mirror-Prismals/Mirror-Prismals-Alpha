// A checkpoint is acknowledged only after every earlier save reaches IndexedDB.
// The worker observes requests between frames, never in an audio callback.
export function createSaveCoordinator({write, request, timeout = 15000}) {
 let sequence = 0, tail = Promise.resolve(), failure = null, closed = false;
 const waiting = new Map();
 function fail(error) {
  failure = error instanceof Error ? error : Error(String(error));
  for (const waiter of waiting.values()) { clearTimeout(waiter.timer); waiter.reject(failure); }
  waiting.clear();
 }
 return {
  receive({files = [], checkpoint = 0, checkpointError = '', checkpointRevision}) {
   const saved = tail.then(async () => {
    if (failure) throw failure;
    if (files.length) await write(files);
    // A later worker checkpoint includes all earlier callers' save requests.
    for(const [id,waiter] of waiting){if(id>checkpoint)continue;clearTimeout(waiter.timer);waiting.delete(id);if(checkpointError)waiter.reject(Error(checkpointError));else waiter.resolve(Number.isSafeInteger(checkpointRevision)&&checkpointRevision>=0?{revision:checkpointRevision}:undefined);}
   });
   tail = saved.catch(fail);
   return saved;
  },
  checkpoint() {
   if (failure) return Promise.reject(failure);
   if (closed) return Promise.reject(Error('Mirror is not running. Your last saved copy is still available.'));
   const id = ++sequence;
   return new Promise((resolve, reject) => {
    const timer = setTimeout(() => { waiting.delete(id); reject(Error('Mirror could not save a fresh checkpoint. Try again when the app is responding.')); }, timeout);
    waiting.set(id, {resolve, reject, timer});
    try { request(id); } catch (error) { fail(error); }
   });
  },
  close(error = Error('Mirror stopped before the checkpoint was saved.')) { closed = true; fail(error); },
 };
}

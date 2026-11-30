// Scheduling only: project ownership, checkpoints, revision checks and network
// requests belong to the injected tick. Nothing is persisted or uploaded here.
export function createBackgroundSync({
 tick, onState = () => {}, interval = 15000,
 online = () => globalThis.navigator?.onLine !== false,
 visible = () => !globalThis.document?.hidden,
 busy = () => false,
 clock = {now: () => Date.now(), setTimeout: (fn, ms) => setTimeout(fn, ms), clearTimeout: id => clearTimeout(id)},
 events = {window: globalThis.window, document: globalThis.document},
} = {}) {
 if (typeof tick !== 'function' || typeof onState !== 'function') throw Error('Background sync needs a tick and state callback');
 if (!Number.isFinite(interval)) throw Error('Invalid background sync interval');
 const cadence = Math.max(15000, interval);
 let enabled = false, stopped = false, paused = false, inFlight = false;
 let generation = 0, timer = null, controller = null, attempts = 0;
 let nextAllowedAt = 0, lastSyncedAt = null;
 let status = 'disabled', detail = '';
 const snapshot = () => Object.freeze({enabled, status, detail, paused, inFlight, retries: attempts, lastSyncedAt});
 function notify() { try { onState(snapshot()); } catch {} }
 function publish(next, message = '') { status = next; detail = String(message).slice(0, 500); notify(); }
 function clearTimer() { if (timer !== null) { clock.clearTimeout(timer); timer = null; } }
 function invalidate() { generation++; controller?.abort(); }
 function environment() { return !online() ? 'offline' : (!visible() || busy()) ? 'waiting' : null; }
 function schedule() {
  clearTimer();
  if (!enabled || stopped || paused || inFlight) return;
  // Waiting conditions still poll at a bounded cadence, because busy state is
  // often internal to the app and need not dispatch a DOM event.
  const unavailable = environment();
  const delay = unavailable ? cadence : Math.max(0, nextAllowedAt - clock.now());
  timer = clock.setTimeout(() => { timer = null; void run(); }, delay);
 }
 async function run() {
  if (!enabled || stopped || paused || inFlight) return;
  const unavailable = environment();
  if (unavailable) { publish(unavailable); schedule(); return; }
  if (clock.now() < nextAllowedAt) { schedule(); return; }
  const current = generation;
  controller = new AbortController();
  const signal = controller.signal;
  const isCurrent = () => enabled && !stopped && !paused && current === generation && !signal.aborted && !environment();
  inFlight = true;
  nextAllowedAt = clock.now() + cadence;
  publish('syncing');
  try {
   if (!isCurrent()) return;
   // Check isCurrent after each await and immediately before a mutating call.
   // Abort cannot retract a server mutation that has already been submitted.
   const result = await tick({isCurrent, signal});
   if (!isCurrent()) return;
   const next = result?.status ?? 'synced';
   if (!['synced', 'waiting', 'needs-review'].includes(next)) throw Error('Invalid background sync result');
   attempts = 0;
   if (next === 'needs-review') paused = true;
   if (next === 'synced') lastSyncedAt = clock.now();
   publish(next, result?.detail ?? '');
  } catch (error) {
   if (!isCurrent()) return;
   // Retry only errors that the network adapter explicitly classifies as
   // transient. Authentication, storage and validation errors never loop.
   if (error?.retryable === true && attempts < 3) {
    attempts++;
    nextAllowedAt = clock.now() + Math.min(120000, cadence * (2 ** attempts));
    publish('waiting', error?.message ?? 'Connection interrupted; retrying later.');
   } else {
    paused = true;
    publish('error', error?.message ?? 'Background sync paused.');
   }
  } finally {
   inFlight = false; controller = null; notify();
   if (enabled && !stopped && !paused) {
    const unavailable = environment();
    if (unavailable) publish(unavailable);
    schedule();
   }
  }
 }
 function wake() {
  if (!enabled || stopped || paused) return;
  const unavailable = environment();
  if (unavailable) { invalidate(); publish(unavailable); }
  else if (!inFlight) publish('waiting');
  schedule();
 }
 const listen = (target, name) => target?.addEventListener?.(name, wake);
 listen(events?.window, 'online'); listen(events?.window, 'offline'); listen(events?.document, 'visibilitychange');
 return {
  snapshot,
  enable() {
   if (stopped || enabled) return false;
   enabled = true; paused = false; attempts = 0; generation++;
   publish(environment() ?? 'waiting'); schedule(); return true;
  },
  disable() {
   enabled = false; paused = false; attempts = 0; invalidate(); clearTimer(); publish('disabled');
  },
  retry() {
   if (!enabled || stopped) return false;
   invalidate(); paused = false; attempts = 0; publish(environment() ?? 'waiting'); schedule(); return true;
  },
  wake,
  stop() {
   enabled = false; stopped = true; paused = false; attempts = 0; invalidate(); clearTimer();
   for (const [target, name] of [[events?.window,'online'],[events?.window,'offline'],[events?.document,'visibilitychange']]) target?.removeEventListener?.(name, wake);
   publish('disabled');
  },
 };
}

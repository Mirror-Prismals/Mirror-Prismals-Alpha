// Origin-local saves. No account, server or network upload is involved.
export function sessionStoreName(url = globalThis.location) {
 const id = new URL(url).searchParams.get('host-session');
 if (!id) return 'mirror-game';
 if (id === '1') return 'mirror-host-preview'; // Original preview copy.
 if (!/^[-a-zA-Z0-9]{1,64}$/.test(id)) throw Error('Invalid local session copy');
 return 'mirror-host-preview-' + id;
}

export function validateSavePath(path) {
 if (typeof path !== 'string' || path.length > 512 || /[\\\0]/.test(path)
     || path.split('/').some(part => !part || part === '.' || part === '..')
     || !(path.startsWith('USER/') || path === 'settings.json' || path === 'vegetation.json')) {
  throw Error('Invalid save path');
 }
 return path;
}

function copyBytes(bytes) {
 if (bytes instanceof ArrayBuffer) return new Uint8Array(bytes.slice(0));
 if (ArrayBuffer.isView(bytes)) return new Uint8Array(bytes.buffer, bytes.byteOffset, bytes.byteLength).slice();
 throw Error('Invalid save bytes');
}

export async function openSaves(name = 'mirror-game', {indexedDB = globalThis.indexedDB} = {}) {
 if (typeof name !== 'string' || !/^[a-zA-Z0-9_-]{1,128}$/.test(name)) throw Error('Invalid browser store name');
 if (!indexedDB) throw Error('Browser storage is unavailable');
 const db = await new Promise((resolve, reject) => {
  let settled = false;
  const fail = error => { settled = true; reject(error); };
  const request = indexedDB.open(name, 1);
  request.onupgradeneeded = () => request.result.createObjectStore('files');
  request.onsuccess = () => {
   if (settled) request.result.close();
   else { settled = true; resolve(request.result); }
  };
  request.onerror = () => fail(request.error || Error('Could not open browser storage'));
  request.onblocked = () => fail(Error('Close other Mirror tabs to upgrade browser storage'));
 });
 db.onversionchange = () => db.close();
 const run = (mode, issue) => new Promise((resolve, reject) => {
  let tx, result, failure;
  try {
   tx = db.transaction('files', mode);
   tx.oncomplete = () => { try { resolve(typeof result === 'function' ? result() : result); } catch (error) { reject(error); } };
   tx.onabort = () => reject(failure || tx.error || Error('Browser storage transaction was cancelled'));
   tx.onerror = () => reject(tx.error || Error('Browser storage transaction failed'));
   result = issue(tx.objectStore('files'), error => { failure = error; tx.abort(); });
  } catch (error) {
   try { tx?.abort(); } catch {}
   reject(error);
  }
 });
 return {
  async load() {
   return run('readonly', store => {
    const keys = store.getAllKeys(), values = store.getAll();
    return () => keys.result.map((path, i) => ({path, bytes: copyBytes(values.result[i])}));
   });
  },
  async read(path) {
   validateSavePath(path);
   return run('readonly', store => { const request = store.get(path); return () => request.result === undefined ? undefined : copyBytes(request.result); });
  },
  async readFiles(paths) {
   if (!Array.isArray(paths)) throw Error('Invalid read batch');
   paths.forEach(validateSavePath);
   return run('readonly', store => {
    const requests = paths.map(path => ({path,request:store.get(path)}));
    return () => requests.filter(item => item.request.result !== undefined).map(item => ({path:item.path,bytes:copyBytes(item.request.result)}));
   });
  },
  async write(files) {
   if (!Array.isArray(files)) throw Error('Invalid save batch');
   // Validate and copy the whole batch before opening a transaction. A failed
   // item cannot leave earlier items committed, and callers may reuse buffers.
   const batch = files.map(file => ({path: validateSavePath(file.path), bytes: copyBytes(file.bytes)}));
   await run('readwrite', store => { for (const file of batch) store.put(file.bytes, file.path); });
  },
  async writeIfEmpty(files) {
   if (!Array.isArray(files)) throw Error('Invalid save batch');
   const batch = files.map(file => ({path: validateSavePath(file.path), bytes: copyBytes(file.bytes)}));
   // The emptiness check and insert share one readwrite transaction. Separate
   // connections (or two tabs creating the same ID) cannot both win and erase
   // the first copy between an earlier read and a later write.
   await run('readwrite', (store, abort) => {
    const count = store.count();
    count.onsuccess = () => {
     if (count.result !== 0) { abort(Error('This local copy already exists')); return; }
     try { for (const file of batch) store.put(file.bytes, file.path); }
     catch (error) { abort(error); }
    };
   });
  },
  async remove(paths) {
   if (!Array.isArray(paths)) throw Error('Invalid removal batch');
   paths.forEach(validateSavePath);
   await run('readwrite', store => { for (const path of paths) store.delete(path); });
  },
  close() { db.close(); }
 };
}

// Two running engines must never autosave into the same browser database.
// Web Locks are origin-scoped and released by the browser if a tab crashes.
export function acquireSessionLease(name, locks = globalThis.navigator?.locks) {
 if (!locks?.request) return Promise.reject(Error('This browser cannot safely open a synced session. Use a browser with Web Locks support.'));
 return new Promise((resolve, reject) => {
  locks.request('mirror-project:' + name, {mode:'exclusive', ifAvailable:true}, lock => {
   if (!lock) { reject(Error('This project copy is already open in another tab. Close that tab before opening this copy.')); return; }
   return new Promise(release => { resolve(release); });
  }).catch(reject);
 });
}

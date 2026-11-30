import {openSaves} from './Storage.mjs';

// This catalog and every project copy stay in this browser. Pairing links,
// wallet identifiers, session cookies and encryption keys never enter it.
export const PROJECT_PATH = 'USER/Workstation/Current.wormwood';
export const BASE_PATH = 'USER/host-base.json';
export const SESSION_PROJECT_LIMIT = 64 * 1024 * 1024;
export const SESSION_CONTAINER_LIMIT = 250000;
const BACKUP_LIMIT = 2 * SESSION_PROJECT_LIMIT + 8192;
const BACKUP_CONTAINER_LIMIT = 2 * SESSION_CONTAINER_LIMIT + 16;
const OBJECT_PROPERTY_LIMIT = 65536;
const CATALOG = 'mirror-session-library';
const PREFIX = 'USER/copies/';
const encode = value => new TextEncoder().encode(JSON.stringify(value));
const decode = bytes => parseJson(new TextDecoder('utf-8', {fatal:true}).decode(bytes));
const plain = value => value !== null && typeof value === 'object' && !Array.isArray(value)
 && (Object.getPrototypeOf(value) === Object.prototype || Object.getPrototypeOf(value) === null);
function idValue(id) {
 if (typeof id !== 'string' || !/^[a-zA-Z0-9_-]{1,64}$/.test(id)) throw Error('Invalid local copy identifier');
 return id;
}
const storeName = id => idValue(id) === '1' ? 'mirror-host-preview' : 'mirror-host-preview-' + id;
function labelValue(value) {
 if (typeof value !== 'string') throw Error('Invalid copy name');
 const label = value.trim();
 if (!label || label.length > 120 || /[\u0000-\u001f\u007f]/.test(label)) throw Error('Use a copy name of 1–120 characters');
 return label;
}
// Count bytes without allocating another complete UTF-8 copy of a large PCM
// document. JSON string escaping differs from ordinary UTF-8 for lone UTF-16
// surrogates and control characters, so account for those explicitly.
function stringBytes(value, quoted = false) {
 let bytes = quoted ? 2 : 0;
 for (let i=0;i<value.length;i++) {
  const code = value.charCodeAt(i);
  if (quoted && (code === 34 || code === 92)) bytes += 2;
  else if (quoted && code < 32) bytes += [8,9,10,12,13].includes(code) ? 2 : 6;
  else if (code < 128) bytes++;
  else if (code < 2048) bytes += 2;
  else if (code >= 0xd800 && code <= 0xdbff && value.charCodeAt(i+1) >= 0xdc00 && value.charCodeAt(i+1) <= 0xdfff) { bytes += 4; i++; }
  else if (code >= 0xd800 && code <= 0xdfff) bytes += quoted ? 6 : 3;
  else bytes += 3;
 }
 return bytes;
}

function parseJson(text, limit = BACKUP_LIMIT) {
 if (text.length > limit || stringBytes(text) > limit) throw Error('Backup exceeds the local copy size limit');
 // Reject pathological nesting before JSON.parse allocates the nested objects.
 // This is only a resource preflight; JSON.parse still validates the grammar.
 let depth=0, containers=0, inString=false, escaped=false;const scopes=[];
 for (let i=0;i<text.length;i++) {
  const code=text.charCodeAt(i);
  if(inString) {
   if(escaped) escaped=false;
   else if(code===92) escaped=true;
   else if(code===34) inString=false;
  } else if(code===34) inString=true;
  else if(code===123||code===91) {
   if(++depth>132) throw Error('Backup is nested too deeply');
   if(++containers>BACKUP_CONTAINER_LIMIT) throw Error('Backup contains too many objects or arrays for this preview');
   scopes.push({object:code===123,properties:0});
  } else if(code===58&&scopes[scopes.length-1]?.object) {
   if(++scopes[scopes.length-1].properties>OBJECT_PROPERTY_LIMIT) throw Error('Backup object contains too many fields for this preview');
  } else if(code===125||code===93) { depth--;scopes.pop(); }
 }
 return JSON.parse(text);
}

function jsonSize(value, limit, description, stats={}) {
 // The stack has one frame per nesting level, never one per PCM sample.
 // Dense numeric arrays therefore require constant auxiliary space.
 const frames=[], active=new WeakSet(); let bytes=0,containers=0;
 const add = amount => { bytes += amount; if(bytes > limit) throw Error(description + ' exceeds the 64 MiB project limit'); };
 function visit(item,depth) {
  if(depth>128) throw Error(description + ' is nested too deeply');
  if(item===null) { add(4); return; }
  if(typeof item==='string') { add(stringBytes(item,true)); return; }
  if(typeof item==='boolean') { add(item?4:5); return; }
  if(typeof item==='number') { if(!Number.isFinite(item)) throw Error('Invalid number in '+description); add(JSON.stringify(item).length); return; }
  if(typeof item!=='object'||(!Array.isArray(item)&&!plain(item))) throw Error('Invalid value in '+description);
  if(active.has(item)) throw Error('Circular object in '+description);
  if('toJSON' in item) throw Error('Invalid serialization method in '+description);
  if(++containers>SESSION_CONTAINER_LIMIT) throw Error(description+' contains too many objects or arrays for this preview (limit '+SESSION_CONTAINER_LIMIT+')');
  const array=Array.isArray(item),keys=array?null:Object.keys(item),length=array?item.length:keys.length;
  if(!array&&length>OBJECT_PROPERTY_LIMIT) throw Error(description+' object contains too many fields for this preview');
  add(2+Math.max(0,length-1));
  active.add(item);frames.push({item,keys,length,index:0,depth,array});
 }
 visit(value,0);
 while(frames.length) {
  const frame=frames[frames.length-1];
  if(frame.index===frame.length) { active.delete(frame.item);frames.pop();continue; }
  const key=frame.array?String(frame.index++):frame.keys[frame.index++];
  if(!frame.array) {
   if(key==='__proto__'||key==='constructor'||key==='prototype') throw Error('Invalid key in '+description);
   add(stringBytes(key,true)+1);
  }
  const descriptor=Object.getOwnPropertyDescriptor(frame.item,key);
  if(!descriptor||!('value' in descriptor)) throw Error('Invalid property in '+description);
  visit(descriptor.value,frame.depth+1);
 }
 stats.containers=containers;
 return bytes;
}
// Preserve native insert rows as opaque project data. This does not load a
// plug-in or permit source paths from a project to become filesystem actions.
function validatePlugins(project) {
 const rows=project.plugins;
 if(rows.length>256)throw Error('Project exceeds 256 plug-in inserts');
 const ids=new Set(),buses=new Set((project.buses?.rows??[]).map(b=>b.id));
 for(const row of rows){
  if(!plain(row)||!Number.isSafeInteger(row.id)||row.id<1||ids.has(row.id))throw Error('Invalid or duplicate plug-in identity');
  ids.add(row.id);
  if(typeof row.track!=='string'||!row.track||row.track.length>128||/[\u0000-\u001f\u007f]/.test(row.track)||(!Object.hasOwn(project.tracks,row.track)&&!buses.has(row.track)&&!['audio','midi','cc','matrix','mix','channel'].includes(row.owner_kind)))throw Error('Plug-in owner is missing');
  if(row.chain!==undefined&&!['playback','preamp'].includes(row.chain))throw Error('Invalid plug-in chain');
  if(!['Stock','VST3','VST2','CLAP','Audio Unit'].includes(row.format)||typeof row.stock!=='boolean'||row.stock!==(row.format==='Stock')||typeof row.instrument!=='boolean'||typeof row.bypassed!=='boolean')throw Error('Invalid plug-in metadata');
  for(const key of ['name',...(row.stock?[]:['plugin_id'])])if(typeof row[key]!=='string'||!row[key]||row[key].length>1024||/[\u0000-\u001f\u007f]/.test(row[key]))throw Error('Invalid plug-in '+key);
  if(!Array.isArray(row.saved_state)||row.saved_state.length>16*1024*1024||row.saved_state.some(n=>!Number.isInteger(n)||n<0||n>255))throw Error('Invalid saved plug-in state');
 }
}

function projectSize(project,stats) {
 const size=jsonSize(project, SESSION_PROJECT_LIMIT, 'Project',stats);
 if (!plain(project) || project.version !== 1 || !plain(project.tracks) || !plain(project.clips)
     || !Array.isArray(project.track_order) || !Array.isArray(project.clip_order) || !Array.isArray(project.plugins)) {
  throw Error('Invalid Mirror project');
 }
 validatePlugins(project);
 return size;
}
export function validateCopyProject(project) { projectSize(project);return project; }
function baseValue(base) {
 if (base === null) return null; // A standalone local project has no host ancestor.
 if (!plain(base) || typeof base.session_id !== 'string' || !/^[a-f0-9]{64}$/.test(base.session_id)
     || !Number.isSafeInteger(base.revision) || base.revision < 0 || !Array.isArray(base.plugins ?? [])) {
  throw Error('Invalid host revision information');
 }
 const result = {session_id:base.session_id, revision:base.revision, plugins:base.plugins ?? []};
 if (base.project !== undefined) {
  const projectStats={},metadataStats={},size=projectSize(base.project,projectStats);
  // Count the ancestor once. Avoid walking every embedded PCM value a second
  // time merely to validate its small surrounding revision metadata.
  result.project=null;
  if(jsonSize(result,SESSION_PROJECT_LIMIT+4096,'Host revision',metadataStats)-4+size>SESSION_PROJECT_LIMIT+4096) throw Error('Host revision exceeds the 64 MiB project limit');
  if(projectStats.containers+metadataStats.containers>SESSION_CONTAINER_LIMIT+8) throw Error('Host revision contains too many objects or arrays for this preview');
  result.project=base.project;
 } else jsonSize(result, SESSION_PROJECT_LIMIT + 4096, 'Host revision');
 return result;
}
function recordValue(record) {
 if (!plain(record) || record.version !== 1) throw Error('Invalid local copy catalog entry');
 const id = idValue(record.id), label = labelValue(record.label);
 if (!((record.session_id === null && record.baseRevision === null)
       || (typeof record.session_id === 'string' && /^[a-f0-9]{64}$/.test(record.session_id)
           && Number.isSafeInteger(record.baseRevision) && record.baseRevision >= 0))
     || !Number.isSafeInteger(record.lastSaved) || record.lastSaved < 0) throw Error('Invalid local copy catalog entry');
 return {version:1,id,label,session_id:record.session_id,baseRevision:record.baseRevision,lastSaved:record.lastSaved};
}

export function serializeCopyBackup({project, base = null, label = 'Mirror session copy'}) {
 validateCopyProject(project); base = baseValue(base); label = labelValue(label);
 // Each component is already bounded above. Serialize once; encoding and
 // decoding a second 128 MiB buffer here triples peak backup memory needlessly.
 return JSON.stringify({format:'mirror-session-backup',version:1,label,project,base});
}

export function createSessionCopies({openStore = openSaves, randomId = () => crypto.randomUUID(), now = () => Date.now()} = {}) {
 async function use(name, action) { const store = await openStore(name); try { return await action(store); } finally { store.close?.(); } }
 async function record(id, base, label, lastSaved = now()) {
  const entry = recordValue({version:1,id,session_id:base?.session_id ?? null,baseRevision:base?.revision ?? null,label,lastSaved});
  await use(CATALOG, store => store.write([{path:PREFIX + id + '.json',bytes:encode(entry)}]));
  return entry;
 }
 async function readCopy(id) {
  idValue(id);
  return use(storeName(id), async store => {
   const files = store.readFiles ? await store.readFiles([PROJECT_PATH,BASE_PATH]) : await store.load();
   const find = path => { const file = files.find(file => file.path === path); if (!file) throw Error('Local copy is incomplete: ' + path); return file.bytes; };
   const projectBytes = find(PROJECT_PATH), baseBytes = find(BASE_PATH);
   if (projectBytes.length > SESSION_PROJECT_LIMIT || baseBytes.length > SESSION_PROJECT_LIMIT + 4096) throw Error('Local copy exceeds the project size limit');
   return {id,project:validateCopyProject(decode(projectBytes)),base:baseValue(decode(baseBytes))};
  });
 }
 async function listCopies() {
  const files = await use(CATALOG, store => store.load());
  return files.filter(file => file.path.startsWith(PREFIX) && file.path.endsWith('.json')).map(file => {
   if (file.bytes.length > 4096) throw Error('Invalid local copy catalog entry');
   const entry = recordValue(decode(file.bytes));
   if (file.path !== PREFIX + entry.id + '.json') throw Error('Local copy catalog identifier mismatch');
   return entry;
  }).sort((a,b) => b.lastSaved - a.lastSaved || a.id.localeCompare(b.id));
 }
 async function registerCopy(id, {label, lastSaved} = {}) {
  const copy = await readCopy(id);
  const existing = (await listCopies()).find(entry => entry.id === id);
  return record(id, copy.base, label ?? existing?.label ?? 'Mirror session copy', lastSaved ?? now());
 }
 async function createCopy({project,base = null,label = 'Mirror session copy',id = randomId()}) {
  idValue(id); labelValue(label); validateCopyProject(project); base = baseValue(base);
  // Snapshot before the first await so later caller edits cannot change the
  // validated project or ancestor while the database is opening.
  const files = [{path:PROJECT_PATH,bytes:encode(project)},{path:BASE_PATH,bytes:encode(base)}];
  // Never reuse a populated store, including a forgotten copy recoverable by
  // its URL. Only an atomic empty-check/insert may reserve a new copy ID.
  await use(storeName(id), store => {
   if (typeof store.writeIfEmpty !== 'function') throw Error('Browser storage cannot safely create a new project copy');
   return store.writeIfEmpty(files);
  });
  try { await record(id,base,label); }
  catch (cause) { const error = Error('The copy was saved, but the browser could not add it to the library. Keep its local URL and try again.'); error.copyId = id; error.cause = cause; throw error; }
  return id;
 }
 async function exportCopy(id) {
  const {project,base} = await readCopy(id);
  const entry = (await listCopies()).find(entry => entry.id === id);
  return serializeCopyBackup({project,base,label:entry?.label ?? 'Mirror session copy'});
 }
 async function importCopy(text) {
  if (typeof text !== 'string') throw Error('Invalid Mirror session backup');
  const backup = parseJson(text);
  if (!plain(backup) || backup.format !== 'mirror-session-backup' || backup.version !== 1) throw Error('Unsupported Mirror session backup');
  // Deliberately ignore outside metadata such as remote URLs, wallet IDs or
  // arbitrary file paths. Import always creates an independent local copy.
  return createCopy({project:backup.project,base:backup.base,label:labelValue(backup.label)});
 }
 async function forgetCopy(id) {
  idValue(id);
  await use(CATALOG, store => store.remove([PREFIX + id + '.json']));
 }
 return {createCopy,readCopy,listCopies,registerCopy,exportCopy,importCopy,forgetCopy,updateCopyMetadata:registerCopy};
}

export const sessionCopies = createSessionCopies();

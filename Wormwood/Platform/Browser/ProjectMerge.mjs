// Manual three-way merge for saved v1 project documents. Arrays (including
// notes, audio samples and ordering) are atomic; this never splices them.
//
// mergeProjects(base, local, remote, {choices: {'/tracks/id/name': 'local'}})
// returns {project, conflicts, unresolved, clean}. An unresolved conflict keeps
// the local value in the candidate, but callers MUST NOT publish it until clean.
// Each conflict has JSON-pointer path, reason, and base/local/remote snapshots
// {present, value?}. Missing is different from null. A grouped conflict at path
// '' additionally has fields: only those related root fields are selected.
// Recompute after every choice: a combination of otherwise valid field choices
// can expose a dependency conflict requiring a grouped choice.
// Native ProjectOpen remains the final document validator before publication.

const MISSING = Symbol('missing');
const DANGEROUS_KEYS = new Set(['__proto__', 'prototype', 'constructor']);
const MAX_DEPTH = 64;
const MAX_NODES = 12_000_000;
const MAX_BYTES = 72 * 1024 * 1024;
const MAX_CONFLICTS = 512;
const STRUCTURE = ['tracks', 'track_order', 'clips', 'clip_order', 'sources',
  'buses', 'playlists', 'treatments', 'warp', 'drums', 'drum_instances',
  'plugins', 'frozen'];
const own = (object, key) => Object.hasOwn(object, key);
const record = value => value !== null && typeof value === 'object' && !Array.isArray(value);
const pointer = key => key.replaceAll('~', '~0').replaceAll('/', '~1');
const member = (object, key) => own(object, key) ? object[key] : MISSING;
const snapshot = value => value === MISSING ? {present: false} : {present: true, value};

function copyJson(value, budget = {nodes: 0, bytes: 0}, depth = 0) {
  if (depth > MAX_DEPTH || ++budget.nodes > MAX_NODES || budget.bytes > MAX_BYTES)
    throw Error('Project exceeds the safe merge size or nesting limit');
  if (value === null || typeof value === 'boolean') {
    budget.bytes += 5;
    return value;
  }
  if (typeof value === 'number' && Number.isFinite(value)) {
    budget.bytes += String(value).length + 1;
    return value;
  }
  if (typeof value === 'string') {
    budget.bytes += new TextEncoder().encode(JSON.stringify(value)).length + 1;
    return value;
  }
  if (typeof value !== 'object' || value === null)
    throw Error('Project contains a value that JSON cannot represent');
  const proto = Object.getPrototypeOf(value);
  if (Array.isArray(value)) {
    if (proto !== Array.prototype || value.length > MAX_NODES)
      throw Error('Project contains an invalid array');
    const result = new Array(value.length);
    for (let i = 0; i < value.length; i++) {
      const descriptor = Object.getOwnPropertyDescriptor(value, String(i));
      if (!descriptor || !own(descriptor, 'value'))
        throw Error('Project arrays must contain ordinary JSON values');
      result[i] = copyJson(descriptor.value, budget, depth + 1);
    }
    // Only indexed elements are JSON array content. Do not allocate another
    // multi-million-entry key list for embedded audio samples.
    if (Object.getOwnPropertySymbols(value).length)
      throw Error('Project arrays cannot contain symbol properties');
    budget.bytes += value.length + 2;
    return result;
  }
  if (proto !== Object.prototype && proto !== null)
    throw Error('Project contains a non-JSON object');
  const result = {};
  for (const key of Reflect.ownKeys(value)) {
    if (typeof key !== 'string' || DANGEROUS_KEYS.has(key))
      throw Error('Project contains an unsafe property name');
    const descriptor = Object.getOwnPropertyDescriptor(value, key);
    if (!descriptor.enumerable || !own(descriptor, 'value'))
      throw Error('Project properties must contain ordinary JSON values');
    budget.bytes += new TextEncoder().encode(JSON.stringify(key)).length + 2;
    result[key] = copyJson(descriptor.value, budget, depth + 1);
  }
  budget.bytes += 2;
  return result;
}

function equal(a, b) {
  if (a === b) return true;
  if (a === MISSING || b === MISSING || typeof a !== typeof b || a === null || b === null)
    return false;
  if (Array.isArray(a) || Array.isArray(b)) {
    if (!Array.isArray(a) || !Array.isArray(b) || a.length !== b.length) return false;
    for (let i = 0; i < a.length; i++) if (!equal(a[i], b[i])) return false;
    return true;
  }
  if (typeof a !== 'object') return false;
  const keys = Object.keys(a);
  if (keys.length !== Object.keys(b).length) return false;
  return keys.every(key => own(b, key) && equal(a[key], b[key]));
}

function orderingIssue(project, mapName, orderName) {
  const map = project[mapName], order = project[orderName];
  if (!record(map) || !Array.isArray(order) || Object.keys(map).length !== order.length ||
      new Set(order).size !== order.length ||
      order.some(id => typeof id !== 'string' || !own(map, id) || map[id]?.id !== id))
    return `The ${orderName} list must match its ${mapName}`;
  return null;
}

// This is a dependency guard, not a second implementation of ProjectOpen.
// It catches merges that are syntactically valid JSON but break the project's
// track/clip/source graph, including alternate takes, treatments and drum racks.
function structureIssue(project) {
  if (!record(project) || project.version !== 1) return 'Only saved v1 projects can be merged';
  for (const [map, order] of [['tracks', 'track_order'], ['clips', 'clip_order']]) {
    const issue = orderingIssue(project, map, order);
    if (issue) return issue;
  }
  if (!record(project.sources)) return 'Project sources must be a map';
  const tracks = project.tracks, sources = project.sources, allClips = new Map();
  const hasTrack = id => typeof id === 'string' && own(tracks, id);
  const hasSource = id => typeof id === 'string' && own(sources, id);
  function clipIssue(clip) {
    if (!record(clip) || typeof clip.id !== 'string' || allClips.has(clip.id))
      return 'Clip identities must be unique';
    allClips.set(clip.id, clip);
    if (clip.track !== '' && !hasTrack(clip.track)) return 'A clip refers to a deleted track';
    if (!record(clip.content) || Object.keys(clip.content).length !== 1)
      return 'A clip has conflicting content types';
    const kind = Object.keys(clip.content)[0];
    if (!['Audio', 'Midi', 'Cc'].includes(kind) || !record(clip.content[kind]))
      return 'A clip has an invalid content type';
    if (kind === 'Audio' && !hasSource(clip.content.Audio.source))
      return 'An audio clip refers to a deleted source';
    return null;
  }
  for (const clip of Object.values(project.clips)) {
    const issue = clipIssue(clip);
    if (issue) return issue;
  }
  if (project.playlists !== undefined) {
    if (!record(project.playlists) || !record(project.playlists.tracks))
      return 'Project playlists must contain a track map';
    for (const [id, playlist] of Object.entries(project.playlists.tracks)) {
      if (!hasTrack(id) || tracks[id].kind !== 'audio' || !Array.isArray(playlist.lanes))
        return 'An alternate take refers to a deleted audio track';
      for (const lane of playlist.lanes.slice(1)) {
        if (!record(lane) || !Array.isArray(lane.clips)) return 'An alternate take is invalid';
        for (const clip of lane.clips) {
          const issue = clipIssue(clip);
          if (issue) return issue;
          if (clip.track !== id || !clip.content.Audio) return 'An alternate take has conflicting audio';
        }
      }
    }
  }
  for (const name of ['treatments', 'warp']) {
    if (project[name] === undefined) continue;
    if (!record(project[name])) return `Project ${name} must be a map`;
    for (const [id, entry] of Object.entries(project[name])) {
      const clip = allClips.get(id);
      if (!clip?.content.Audio || !record(entry) || clip.content.Audio.source !== entry.source_id)
        return `A ${name} entry refers to a different or deleted audio clip`;
    }
  }
  for (const [id, track] of Object.entries(tracks)) {
    if (!record(track) || track.id !== id) return 'Track identities must match their map keys';
    for (const key of ['gain_target', 'cc_comp_parent']) {
      if (track[key] != null && !hasTrack(track[key]))
        return 'A track control refers to a deleted track';
    }
  }
  if (project.drums !== undefined) {
    if (!Array.isArray(project.drums)) return 'Project drums must be an array';
    for (const channel of project.drums)
      if (!record(channel) || !hasTrack(channel.track) ||
          (channel.source != null && !hasSource(channel.source)))
        return 'A drum channel refers to a deleted track or source';
  }
  if (project.drum_instances !== undefined) {
    if (!record(project.drum_instances)) return 'Project drum instances must be a map';
    for (const [id, index] of Object.entries(project.drum_instances))
      if (!allClips.has(id) || !Number.isInteger(index) || index < 0 || index >= (project.drums?.length ?? 0))
        return 'A drum clip refers to a missing channel';
  }
  if (project.frozen !== undefined) {
    if (!record(project.frozen)) return 'Frozen tracks must be a map';
    for (const [id, entry] of Object.entries(project.frozen))
      if (!hasTrack(id) || !record(entry) || !hasSource(entry.source) || !allClips.has(entry.clip))
        return 'A frozen track refers to deleted content';
  }
  if (project.plugins !== undefined) {
    if (!Array.isArray(project.plugins)) return 'Project plugins must be an array';
    const buses = new Set((project.buses?.rows ?? []).map(bus => bus.id));
    for (const plugin of project.plugins)
      if (!record(plugin) || (!hasTrack(plugin.track) && !buses.has(plugin.track)
          && !['audio','midi','cc','matrix','mix','channel'].includes(plugin.owner_kind)))
        return 'A plugin refers to a deleted track or bus';
  }
  return null;
}

function structuralSnapshot(project, fields) {
  const value = {};
  for (const field of fields) if (own(project, field)) value[field] = project[field];
  return {present: true, value};
}

export function mergeProjects(baseValue, localValue, remoteValue, {choices = {}} = {}) {
  if (!record(choices) || (Object.getPrototypeOf(choices) !== Object.prototype && Object.getPrototypeOf(choices) !== null))
    throw Error('Merge choices must be a map');
  for (const key of Object.keys(choices)) {
    const descriptor = Object.getOwnPropertyDescriptor(choices, key);
    if (!own(descriptor, 'value') || !['local', 'remote'].includes(descriptor.value))
      throw Error('Choose local or remote for each conflict');
  }
  const [base, local, remote] = [baseValue, localValue, remoteValue].map((value, index) => {
    const budget = {nodes: 0, bytes: 0}, copy = copyJson(value, budget);
    if (budget.bytes > MAX_BYTES) throw Error('Project exceeds the safe merge size limit');
    const issue = structureIssue(copy);
    if (issue) throw Error(`Invalid ${['base', 'local', 'remote'][index]} project: ${issue}`);
    return copy;
  });
  let conflicts = [];
  function conflict(path, original, left, right, reason = 'both_changed') {
    if (conflicts.length >= MAX_CONFLICTS) throw Error('Too many conflicts; keep separate project copies');
    const choice = own(choices, path) ? choices[path] : null;
    conflicts.push({path, reason, base: snapshot(original), local: snapshot(left), remote: snapshot(right), choice});
    return choice === 'remote' ? right : left;
  }
  function merge(original, left, right, path) {
    if (equal(left, right)) return left;
    if (equal(original, left)) return right;
    if (equal(original, right)) return left;
    if (record(original) && record(left) && record(right)) {
      const result = {};
      const keys = new Set([...Object.keys(original), ...Object.keys(left), ...Object.keys(right)]);
      for (const key of [...keys].sort()) {
        const value = merge(member(original, key), member(left, key), member(right, key), `${path}/${pointer(key)}`);
        if (value !== MISSING) result[key] = value;
      }
      return result;
    }
    return conflict(path, original, left, right,
      left === MISSING || right === MISSING ? 'deleted_and_changed' : 'both_changed');
  }
  const project = merge(base, local, remote, '');
  let issue = structureIssue(project);
  // Moving the timeline origin rebases clip coordinates together. It cannot
  // safely combine with a different device's arrangement edits by field alone.
  const localRebase = !equal(base.zero, local.zero), remoteRebase = !equal(base.zero, remote.zero);
  const structuralChanged = side => STRUCTURE.some(field => !equal(member(base, field), member(side, field)));
  const differentOrigins = !equal(local.zero, remote.zero);
  const rebaseConflict = differentOrigins && ((localRebase && structuralChanged(remote)) ||
    (remoteRebase && structuralChanged(local)));
  if (rebaseConflict) issue = 'Timeline-origin changes and arrangement edits must be kept together';
  if (issue) {
    const fields = rebaseConflict ? [...STRUCTURE, 'zero'] : STRUCTURE;
    conflicts = conflicts.filter(item => !fields.some(field => item.path === `/${field}` || item.path.startsWith(`/${field}/`)));
    const choice = own(choices, '') ? choices[''] : null;
    const group = {path: '', reason: 'related_changes', detail: issue, fields: [...fields],
      base: structuralSnapshot(base, fields), local: structuralSnapshot(local, fields),
      remote: structuralSnapshot(remote, fields), choice};
    conflicts.push(group);
    const selection = choice === 'remote' ? group.remote.value : group.local.value;
    for (const field of fields) {
      if (own(selection, field)) project[field] = selection[field];
      else delete project[field];
    }
    // The grouped selection is an intact branch graph, so it must be valid.
    const remaining = structureIssue(project);
    if (remaining) throw Error(`These project changes cannot be combined safely: ${remaining}`);
  }
  const unresolved = conflicts.filter(item => !item.choice);
  return {project, conflicts, unresolved, clean: unresolved.length === 0};
}

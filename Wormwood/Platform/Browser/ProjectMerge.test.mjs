import test from 'node:test';
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {mergeProjects} from './ProjectMerge.mjs';

const clone = value => structuredClone(value);
function fixture() {
  return {version: 1, tracks: {a: {id: 'a', kind: 'midi', name: 'Keys', gain: 1, mute: false},
    b: {id: 'b', kind: 'midi', name: 'Bass', gain: 1, mute: false}}, track_order: ['a', 'b'],
  clips: {c: {id: 'c', track: 'a', start: 0, gain: 1,
    content: {Midi: {bpm: 120, notes: [{id: 'n', pitch: 60}]}}}}, clip_order: ['c'],
  sources: {}, plugins: [], buses: {rows: []}, playlists: {tracks: {}},
  treatments: {}, warp: {}, drums: [], drum_instances: {}, frozen: {},
  timing: {map: {bpm: 120}}, zero: 0};
}

test('independent track, clip and timing edits merge without mutating input documents', () => {
  const base = fixture(), local = clone(base), remote = clone(base);
  local.tracks.a.gain = 0.5; remote.tracks.b.name = 'Bass guitar'; remote.timing.map.bpm = 100;
  const before = [base, local, remote].map(JSON.stringify);
  const result = mergeProjects(base, local, remote);
  assert.equal(result.clean, true);
  assert.equal(result.project.tracks.a.gain, 0.5);
  assert.equal(result.project.tracks.b.name, 'Bass guitar');
  assert.equal(result.project.timing.map.bpm, 100);
  result.project.tracks.a.gain = 7;
  assert.deepEqual([base, local, remote].map(JSON.stringify), before);
});

test('identical concurrent edits are clean and field conflicts require explicit choices', () => {
  const base = fixture(), local = clone(base), remote = clone(base);
  local.tracks.a.name = remote.tracks.a.name = 'Shared';
  local.tracks.a.gain = 0.3; remote.tracks.a.gain = 0.7;
  local.tracks.b.name = 'Local bass'; remote.timing.map.bpm = 90;
  let result = mergeProjects(base, local, remote);
  assert.equal(result.clean, false);
  assert.equal(result.unresolved.length, 1);
  assert.equal(result.conflicts[0].path, '/tracks/a/gain');
  assert.deepEqual(result.conflicts[0].base, {present: true, value: 1});
  assert.equal(result.project.tracks.a.gain, 0.3);
  result = mergeProjects(base, local, remote, {choices: {'/tracks/a/gain': 'remote'}});
  assert.equal(result.clean, true);
  assert.equal(result.project.tracks.a.gain, 0.7);
  assert.equal(result.project.tracks.a.name, 'Shared');
  assert.equal(result.project.tracks.b.name, 'Local bass');
  assert.equal(result.project.timing.map.bpm, 90);
});

test('missing values differ from null and property names use JSON-pointer escaping', () => {
  const base = fixture(); base['settings/~'] = {nullable: null};
  const local = clone(base), remote = clone(base);
  delete local['settings/~'].nullable; remote['settings/~'].nullable = false;
  let result = mergeProjects(base, local, remote);
  const conflict = result.conflicts[0];
  assert.equal(conflict.path, '/settings~1~0/nullable');
  assert.equal(conflict.reason, 'deleted_and_changed');
  assert.deepEqual(conflict.base, {present: true, value: null});
  assert.deepEqual(conflict.local, {present: false});
  assert.equal(Object.hasOwn(result.project['settings/~'], 'nullable'), false);
  result = mergeProjects(base, local, remote, {choices: {[conflict.path]: 'remote'}});
  assert.equal(result.project['settings/~'].nullable, false);
  assert.equal(result.clean, true);
});

test('note arrays are atomic; simultaneous edits never splice or discard notes silently', () => {
  const base = fixture(), local = clone(base), remote = clone(base);
  local.clips.c.content.Midi.notes.push({id: 'local', pitch: 62});
  remote.clips.c.content.Midi.notes[0].pitch = 70;
  const path = '/clips/c/content/Midi/notes';
  const result = mergeProjects(base, local, remote, {choices: {[path]: 'remote'}});
  assert.equal(result.clean, true);
  assert.deepEqual(result.conflicts.map(conflict => conflict.path), [path]);
  assert.deepEqual(result.project.clips.c.content.Midi.notes, remote.clips.c.content.Midi.notes);
});

test('one-sided additions and deletions preserve map ordering and independent edits', () => {
  const base = fixture(), local = clone(base), remote = clone(base);
  local.tracks.extra = {id: 'extra', kind: 'midi', name: 'New'};
  local.track_order.push('extra');
  delete remote.clips.c; remote.clip_order = [];
  const result = mergeProjects(base, local, remote);
  assert.equal(result.clean, true);
  assert.deepEqual(result.project.track_order, ['a', 'b', 'extra']);
  assert.deepEqual(result.project.clips, {});
});

test('deleting a track while another device adds a clip produces a related-change conflict', () => {
  const base = fixture(), local = clone(base), remote = clone(base);
  delete local.tracks.b; local.track_order = ['a']; local.timing.map.bpm = 90;
  remote.clips.new = {...clone(remote.clips.c), id: 'new', track: 'b'};
  remote.clip_order.push('new');
  let result = mergeProjects(base, local, remote);
  assert.equal(result.clean, false);
  assert.equal(result.conflicts.length, 1);
  assert.equal(result.conflicts[0].path, '');
  assert.equal(result.conflicts[0].reason, 'related_changes');
  assert.match(result.conflicts[0].detail, /deleted track/);
  result = mergeProjects(base, local, remote, {choices: {'': 'remote'}});
  assert.equal(result.clean, true);
  assert.equal(result.project.clips.new.track, 'b');
  assert.equal(result.project.tracks.b.name, 'Bass');
  assert.equal(result.project.timing.map.bpm, 90);
  result = mergeProjects(base, local, remote, {choices: {'': 'local'}});
  assert.equal(result.clean, true);
  assert.equal(Object.hasOwn(result.project.clips, 'new'), false);
  assert.equal(Object.hasOwn(result.project.tracks, 'b'), false);
});

test('concurrent track additions with incompatible order require an explicit grouped choice', () => {
  const base = fixture(), local = clone(base), remote = clone(base);
  local.tracks.x = {id: 'x', name: 'X'}; local.track_order.push('x');
  remote.tracks.y = {id: 'y', name: 'Y'}; remote.track_order.push('y');
  const result = mergeProjects(base, local, remote);
  assert.equal(result.clean, false);
  assert.equal(result.conflicts[0].reason, 'related_changes');
  assert.deepEqual(result.project.track_order, ['a', 'b', 'x']);
  assert.equal(Object.hasOwn(result.project.tracks, 'y'), false);
});

test('source deletion against a new audio clip cannot produce a clean dangling reference', () => {
  const base = fixture(); base.sources.s = {sample_rate: 48000, channels: 1, samples: [0, 0]};
  const local = clone(base), remote = clone(base); delete local.sources.s;
  remote.clips.audio = {id: 'audio', track: 'a', content: {Audio: {source: 's', duration: 1}}};
  remote.clip_order.push('audio');
  const result = mergeProjects(base, local, remote);
  assert.equal(result.clean, false); assert.match(result.conflicts[0].detail, /deleted source/);
});

test('control-track references to removed tracks are grouped with their dependencies', () => {
  const base = fixture(), local = clone(base), remote = clone(base);
  delete local.tracks.b; local.track_order = ['a'];
  remote.tracks.a.gain_target = 'b';
  assert.equal(mergeProjects(base, local, remote).conflicts[0].reason, 'related_changes');
});

test('timeline rebase cannot silently combine with edits in the previous coordinate system', () => {
  const base = fixture(), local = clone(base), remote = clone(base);
  local.zero = 10; local.clips.c.start = 10;
  remote.clips.c.gain = 0.5; remote.timing.map.bpm = 140;
  const result = mergeProjects(base, local, remote, {choices: {'': 'local'}});
  assert.equal(result.clean, true);
  assert.equal(result.conflicts[0].reason, 'related_changes');
  assert.equal(result.project.zero, 10); assert.equal(result.project.clips.c.gain, 1);
  assert.equal(result.project.timing.map.bpm, 140);
});

test('matching timeline origins do not create an unnecessary grouped conflict', () => {
  const base = fixture(), local = clone(base), remote = clone(base);
  local.zero = remote.zero = 10; local.clips.c.start = remote.clips.c.start = 10;
  local.clips.c.gain = 0.5; remote.tracks.b.name = 'Same coordinates';
  const result = mergeProjects(base, local, remote);
  assert.equal(result.clean, true);
  assert.equal(result.project.clips.c.gain, 0.5);
  assert.equal(result.project.tracks.b.name, 'Same coordinates');
});

test('resolving a content-type conflict cannot combine incompatible variants', () => {
  const base = fixture(), local = clone(base), remote = clone(base);
  local.clips.c.content = {Cc: {points: [], duration: 1}};
  remote.clips.c.content.Midi.bpm = 100;
  const result = mergeProjects(base, local, remote, {choices: {'/clips/c/content/Midi': 'remote'}});
  assert.equal(result.clean, false);
  assert.equal(result.conflicts[0].reason, 'related_changes');
  assert.equal(Object.keys(result.project.clips.c.content).length, 1);
});

test('unsafe keys, accessors, cycles, non-JSON values and excessive nesting are rejected', () => {
  const base = fixture();
  for (const evil of [JSON.parse('{"__proto__":{"polluted":true}}'),
    JSON.parse('{"constructor":{"prototype":{"polluted":true}}}'), {bad: Infinity},
    {bad: undefined}, {bad: new Date()}]) {
    assert.throws(() => mergeProjects(base, {...base, extra: evil}, base));
  }
  let getterRan = false; const accessor = {};
  Object.defineProperty(accessor, 'bad', {enumerable: true, get() {getterRan = true; return 1;}});
  assert.throws(() => mergeProjects(base, {...base, extra: accessor}, base));
  assert.equal(getterRan, false);
  const cyclic = {}; cyclic.self = cyclic;
  assert.throws(() => mergeProjects(base, {...base, extra: cyclic}, base), /nesting/);
  assert.equal({}.polluted, undefined);
  assert.throws(() => mergeProjects(base, base, base, {choices: {'': 'anything'}}), /local or remote/);
});

test('invalid branch references fail before merge rather than becoming a selectable option', () => {
  const base = fixture(), local = clone(base); local.clips.c.track = 'missing';
  assert.throws(() => mergeProjects(base, local, base), /Invalid local project.*deleted track/);
});

test('large embedded audio is retained exactly while unrelated fields merge', () => {
  const base = fixture(); base.sources.audio = {channels: 1, sample_rate: 48000,
    samples: Array.from({length: 300_000}, (_, i) => (i % 100) / 100)};
  const local = clone(base), remote = clone(base);
  local.tracks.a.name = 'Edited locally'; remote.tracks.b.gain = 0.6;
  const result = mergeProjects(base, local, remote);
  assert.equal(result.clean, true);
  assert.deepEqual(result.project.sources.audio, base.sources.audio);
  assert.equal(result.project.tracks.a.name, 'Edited locally');
  assert.equal(result.project.tracks.b.gain, 0.6);
});

test('the existing native host fixture merges without schema substitutions', async () => {
  const base = JSON.parse(await readFile(new URL('../../output/session-host/test-session.wormwood', import.meta.url)));
  const local = clone(base), remote = clone(base), id = base.track_order[0];
  local.tracks[id].name = 'Local edit'; remote.tracks[id].gain = 0.55;
  const result = mergeProjects(base, local, remote);
  assert.equal(result.clean, true);
  assert.equal(result.project.tracks[id].name, 'Local edit');
  assert.equal(result.project.tracks[id].gain, 0.55);
});

test('typed inactive plug-in rows remain intact when a track is deleted and edits merge',()=>{
  const base=fixture();base.plugins=[{id:1,track:'a',owner_kind:'midi',name:'Synth',saved_state:[0,255,7],vendor:{opaque:'keep'}}];
  const local=clone(base),remote=clone(base);delete local.tracks.a;local.track_order=['b'];delete local.clips.c;local.clip_order=[];remote.tracks.b.name='Remote bass';
  const result=mergeProjects(base,local,remote);assert.equal(result.clean,true);assert.equal(result.project.tracks.a,undefined);assert.equal(result.project.tracks.b.name,'Remote bass');assert.deepEqual(result.project.plugins,base.plugins);
});

test('untyped or unknown-owner-kind orphan plug-ins are rejected before merge',()=>{
  const base=fixture();
  for(const owner_kind of [undefined,null,'retired','unknown']){
    const local=clone(base);local.plugins=[{id:1,track:'deleted',owner_kind}];if(owner_kind===undefined)delete local.plugins[0].owner_kind;
    assert.throws(()=>mergeProjects(base,local,base),/Invalid local project.*deleted track or bus/);
  }
});

import test from 'node:test';
import assert from 'node:assert/strict';
import { BrowserInput } from './Input.mjs';
class Surface extends EventTarget {
  width = 800; height = 600; clientWidth = 400; clientHeight = 300;
  hasAttribute() { return false; }
  getBoundingClientRect() { return { left: 10, top: 20, width: 400, height: 300 }; }
  focus() { this.dispatchEvent(new Event('focus')); }
  setPointerCapture() {}
}
function send(target, type, values = {}) {
  const event = new Event(type, { cancelable: true });
  const {timeStamp, ...properties}=values;
  if(timeStamp!==undefined)Object.defineProperty(event,'timeStamp',{value:timeStamp});
  Object.assign(event, properties); target.dispatchEvent(event); return event;
}
test('game input preserves held movement and consumes transient motion once', () => {
  globalThis.window = new Surface(); globalThis.document = new Surface();
  const canvas = new Surface(), input = new BrowserInput(canvas);
  canvas.focus(); document.pointerLockElement = canvas; input.setPointerMode(false);
  send(canvas, 'keydown', { code: 'KeyW', repeat: false });
  send(canvas, 'pointermove', { clientX: 210, clientY: 170, movementX: 8, movementY: -3 });
  send(canvas, 'keydown', { code: 'Escape', repeat: false });
  const first = input.sample();
  assert.equal(first.flight.move[0], true);
  assert.deepEqual(first.flight.look, [8,-3]);
  assert.deepEqual(first.flight.workstation.editor.pointer, [200,150]);
  assert.equal(first.keys[1], true);
  const second = input.sample();
  assert.equal(second.flight.move[0], true);
  assert.deepEqual(second.flight.look, [0,0]);
  assert.equal(second.keys[1], false);
  send(window, 'blur');
  const blurred = input.sample();
  assert.equal(blurred.flight.move[0], false);
  assert.equal(blurred.flight.workstation.editor.pointer, null);
  assert.equal(blurred.flight.workstation.editor.transport_pointer_cancelled, true);
  input.dispose();
});
test('pointer lock is requested only by a pointer gesture and listeners are removed', async () => {
  globalThis.window = new Surface(); globalThis.document = new Surface();
  const canvas = new Surface(); let requests = 0;
  canvas.requestPointerLock = () => { requests++; return Promise.resolve(); };
  const input = new BrowserInput(canvas); input.setPointerMode(false);
  assert.equal(requests, 0);
  send(canvas, 'pointerdown', { button: 0, pointerId: 1, clientX: 10, clientY: 20 });
  assert.equal(requests, 1);
  assert.equal(input.sample().flight.select, true);
  input.dispose(); canvas.focus(); send(canvas, 'keydown', { code: 'KeyW' });
  assert.equal(input.sample().flight.move[0], false);
});

test('a complete click between game frames retains its down and up edges',()=>{
 globalThis.window=new Surface();globalThis.document=new Surface();const canvas=new Surface(),input=new BrowserInput(canvas);
 send(canvas,'pointerdown',{button:0,pointerId:1,clientX:110,clientY:120});
 send(canvas,'pointerup',{button:0,pointerId:1,clientX:110,clientY:120});
 assert.equal(input.sample().flight.select,true);assert.equal(input.sample().flight.select,false);input.dispose();
});

test('editing chords survive release between frames and use native draw keys',()=>{
 globalThis.window=new Surface();globalThis.document=new Surface();const canvas=new Surface(),input=new BrowserInput(canvas);canvas.focus();
 send(canvas,'keydown',{code:'KeyM',metaKey:true,shiftKey:true,repeat:false});
 send(window,'keyup',{code:'KeyM'});
 assert.equal(input.sample().flight.workstation.editor.create_range_pressed,true);
 assert.equal(input.sample().flight.workstation.editor.create_range_pressed,false);
 send(canvas,'keydown',{code:'KeyB',repeat:false});assert.equal(input.sample().flight.workstation.editor.paint,true);
 send(canvas,'keydown',{code:'KeyE',ctrlKey:true,repeat:false});send(window,'blur');
 assert.equal(input.sample().flight.workstation.editor.split_clip_pressed,false);input.dispose();
});

test('MIDI taps retain press and release across polls without changing movement', () => {
  globalThis.window = new Surface(); globalThis.document = new Surface();
  const canvas = new Surface(), input = new BrowserInput(canvas);
  canvas.focus();
  send(canvas, 'keydown', { code: 'KeyW', timeStamp: 100 });
  send(canvas, 'keydown', { code: 'KeyS' });
  send(canvas, 'keydown', { code: 'KeyW', repeat: true });
  send(window, 'keyup', { code: 'KeyW', timeStamp: 155 });
  send(window, 'keyup', { code: 'KeyS' });
  const pressed = input.sample().flight;
  assert.deepEqual(pressed.workstation.editor.computer_midi.keys.slice(2, 4), [true, true]);
  assert.deepEqual(pressed.move.slice(0, 2), [false, false]);
  const released = input.sample().flight.workstation.editor.computer_midi;
  assert.equal(released.release_ms[2],55);
  assert.deepEqual(released.keys.slice(2, 4), [false, false]);
  assert.equal(input.sample().flight.workstation.editor.computer_midi.keys[2], false);
  input.dispose();
});

test('MIDI ignores editing chords and blur clears unconsumed edges', () => {
  globalThis.window = new Surface(); globalThis.document = new Surface();
  const canvas = new Surface(), input = new BrowserInput(canvas);
  canvas.focus();
  send(canvas, 'keydown', { code: 'KeyE', ctrlKey: true });
  send(window, 'keyup', { code: 'KeyE' });
  send(canvas, 'keydown', { code: 'KeyY', altKey: true });
  send(window, 'keyup', { code: 'KeyY' });
  const editor = input.sample().flight.workstation.editor;
  assert.equal(editor.split_clip_pressed, true);
  assert(editor.computer_midi.keys.every(key => !key));
  send(canvas, 'keydown', { code: 'KeyW' });
  send(window, 'keyup', { code: 'KeyW' });
  send(canvas, 'keydown', { code: 'KeyA' });
  send(window, 'blur');
  canvas.focus();
  const afterBlur = input.sample().flight.workstation.editor.computer_midi;
  assert.equal(afterBlur.cancelled, true);
  assert(afterBlur.keys.every(key => !key));
  assert(input.sample().flight.workstation.editor.computer_midi.keys.every(key => !key));
  input.dispose();
});

test('a MIDI edge overflow eventually converges to the released state', () => {
  globalThis.window = new Surface(); globalThis.document = new Surface();
  const canvas = new Surface(), input = new BrowserInput(canvas);
  canvas.focus();
  for (let i = 0; i < 53; i++) {
    send(canvas, 'keydown', { code: 'KeyW' });
    send(window, 'keyup', { code: 'KeyW' });
  }
  const note = () => input.sample().flight.workstation.editor.computer_midi.keys[2];
  for (let i = 0; i < 8; i++) note();
  assert.equal(note(), false);
  assert.equal(note(), false);
  input.dispose();
});


test('full QWERTY retains shared piano tap edges and covers Tab Enter Backspace', () => {
 globalThis.window=new Surface();globalThis.document=new Surface();
 const canvas=new Surface(),input=new BrowserInput(canvas);canvas.focus();
 for(const code of ['KeyW','Tab','Enter','Backspace']){send(canvas,'keydown',{code,timeStamp:10});send(window,'keyup',{code,timeStamp:20});}
 const on=input.sample().flight.workstation.editor.computer_midi;
 assert.equal(on.full.length,50);assert.equal(on.full.filter(Boolean).length,4);
 assert.equal(on.full[24],true);assert.equal(on.keys[2],true);
 const off=input.sample().flight.workstation.editor.computer_midi;
 assert(off.full.every(v=>!v));assert(off.keys.every(v=>!v));input.dispose();
});

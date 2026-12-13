// DOM input adapter for the existing ApplicationSystem flight packet.
// The browser owns event collection; game Systems own interpretation.
const MIDI_NOTE_KEYS=['CapsLock','KeyA','KeyW','KeyS','KeyE','KeyD','KeyF','KeyT','KeyG','KeyY','KeyH','KeyU','KeyJ','KeyK','KeyO','KeyL','KeyP','Semicolon','Quote','BracketRight','Enter','Backslash'];
const FULL_KEYS=['KeyZ','KeyX','KeyC','KeyV','KeyB','KeyN','KeyM','Comma','Period','Slash','KeyA','KeyS','KeyD','KeyF','KeyG','KeyH','KeyJ','KeyK','KeyL','Semicolon','Quote','Enter','Tab','KeyQ','KeyW','KeyE','KeyR','KeyT','KeyY','KeyU','KeyI','KeyO','KeyP','BracketLeft','BracketRight','Backslash','Backquote','Digit1','Digit2','Digit3','Digit4','Digit5','Digit6','Digit7','Digit8','Digit9','Digit0','Minus','Equal','Backspace'];
const MIDI_OCTAVE_KEYS=['KeyZ','KeyX'];
const MIDI_KEYS=new Set([...MIDI_NOTE_KEYS,...MIDI_OCTAVE_KEYS,...FULL_KEYS]);
const MAX_MIDI_EDGES_PER_KEY=8;

export class BrowserInput {
  constructor(canvas) {
    this.canvas = canvas; this.keys = new Set(); this.presses = new Set();
    this.buttons = new Set(); this.delta = [0, 0]; this.wheel = [0, 0];
    this.pointer = [0, 0]; this.pointerMode = true; this.focused = false;
    this.cancelled = false; this.listeners = [];this.keyEvents=[];this.pointerEvents=[];this.mouseQueue=[];this.sampledButtons=new Set();this.commands=new Set();
    this.midiHeld=new Set();this.midiEdges=new Map();this.midiDownAt=new Map();
    if (!canvas.hasAttribute('tabindex')) canvas.tabIndex = 0;
    const on = (target, name, fn, options) => {
      target.addEventListener(name, fn, options);
      this.listeners.push(() => target.removeEventListener(name, fn, options));
    };
    on(canvas, 'focus', () => { this.focused = true; });
    on(canvas, 'blur', () => this.reset());
    on(window, 'blur', () => this.reset());
    on(document, 'visibilitychange', () => { if (document.hidden) this.reset(); });
    on(canvas, 'keydown', e => {
      if (!e.repeat) this.presses.add(e.code);
      const command=e.ctrlKey||e.metaKey;
      if(this.focused&&!e.repeat&&!command&&!e.altKey&&MIDI_KEYS.has(e.code))this.queueMidiKey(e.code,true,e.timeStamp);
      if(!e.repeat){
        if(command&&e.shiftKey&&e.code==='KeyM')this.commands.add('range');
        if(command&&!e.shiftKey&&!e.altKey&&e.code==='KeyL')this.commands.add('loop');
        if(command&&!e.shiftKey&&!e.altKey&&e.code==='KeyD')this.commands.add('deselect');
        if(command&&!e.shiftKey&&!e.altKey&&e.code==='KeyE')this.commands.add('split');
        if(command&&e.shiftKey&&e.code==='KeyE')this.commands.add('export');
        if(command&&e.code==='KeyZ')this.commands.add(e.shiftKey?'redo':'undo');
        if(!command&&!e.shiftKey&&!e.altKey&&e.code==='KeyF')this.commands.add('freeze');
        if(!command&&!e.shiftKey&&!e.altKey&&e.code==='KeyZ')this.commands.add('preamp');
      }
      const code=({Enter:257,Escape:256,Backspace:259,Delete:261,ArrowLeft:263,ArrowRight:262,ArrowUp:265,ArrowDown:264,Tab:258})[e.code]??(e.code.startsWith('Key')?e.code.charCodeAt(3):0);
      if(code)this.keyEvents.push([code,(e.shiftKey?1:0)|(e.ctrlKey?2:0)|(e.altKey?4:0)|(e.metaKey?8:0)]);
      this.keys.add(e.code);
      if (['Space', 'Tab', 'ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight'].includes(e.code)||command) e.preventDefault();
    });
    on(window, 'keyup', e => {
      this.keys.delete(e.code);
      if(this.midiHeld.has(e.code))this.queueMidiKey(e.code,false,e.timeStamp);
    });
    on(canvas, 'pointerdown', e => {
      canvas.focus(); this.focused = true; this.buttons.add(e.button);
      canvas.setPointerCapture?.(e.pointerId); this.position(e);this.pointerEvents.push({pointer:[...this.pointer],left:e.button===0});this.mouseQueue.push({point:[...this.pointer],button:e.button,down:true});
      // Pointer lock is requested only inside a real user gesture.
      if (!this.pointerMode && document.pointerLockElement !== canvas)
        Promise.resolve(canvas.requestPointerLock?.()).catch(() => {});
    });
    on(canvas, 'pointerup', e => { this.buttons.delete(e.button); this.position(e);this.pointerEvents.push({pointer:[...this.pointer],left:false});this.mouseQueue.push({point:[...this.pointer],button:e.button,down:false}); });
    on(canvas, 'pointercancel', () => this.reset());
    on(canvas, 'pointermove', e => {
      this.position(e);
      if (this.focused) { this.delta[0] += e.movementX || 0; this.delta[1] += e.movementY || 0; }
    });
    on(canvas, 'wheel', e => {
      // The game consumes wheel steps, while DOM pixel deltas use positive-down.
      e.preventDefault(); const scale = e.deltaMode === 1 ? 1 : e.deltaMode === 2 ? 10 : 1/100;
      this.wheel[0] -= e.deltaX * scale; this.wheel[1] -= e.deltaY * scale;
    }, { passive: false });
    on(canvas, 'contextmenu', e => e.preventDefault());
  }
  position(e) {
    const r = this.canvas.getBoundingClientRect();
    this.pointer = [(e.clientX - r.left) * this.canvas.clientWidth / Math.max(1, r.width),
      (e.clientY - r.top) * this.canvas.clientHeight / Math.max(1, r.height)];
  }
  queueMidiKey(code, down, time) {
    if(this.midiHeld.has(code)===down)return;
    if(down)this.midiHeld.add(code);else this.midiHeld.delete(code);
    const edges=this.midiEdges.get(code)??[];
    // If sampling stalls, converge to the real state so a release cannot stick.
    if(edges.length>=MAX_MIDI_EDGES_PER_KEY)edges.length=0;
    const start=this.midiDownAt.get(code);
    if(down)this.midiDownAt.set(code,time);else this.midiDownAt.delete(code);
    edges.push({down,duration:!down&&time>start?time-start:null});
    this.midiEdges.set(code,edges);
  }
  reset() {
    this.focused = false; this.keys.clear(); this.presses.clear(); this.buttons.clear();
    this.midiHeld.clear();this.midiEdges.clear();this.midiDownAt.clear();
    this.delta = [0, 0]; this.wheel = [0, 0]; this.keyEvents=[];this.pointerEvents=[];this.mouseQueue=[];this.sampledButtons.clear();this.commands.clear();this.cancelled = true;
  }
  setPointerMode(pointer) {
    this.pointerMode = !!pointer;
    if (pointer && document.pointerLockElement === this.canvas) document.exitPointerLock();
  }
  sample() {
    const held = code => this.focused && this.keys.has(code);
    const pressed = code => this.focused && this.presses.has(code);
    // The MIDI sender consumes key levels. Deliver each key's retained edges
    // on consecutive samples so a tap between polls still produces both edges.
    const releases={}, midiLevels=new Map();
    const midiHeld=code=>{
      if(midiLevels.has(code))return midiLevels.get(code);
      const edges=this.midiEdges.get(code);
      if(!edges)return this.focused&&this.midiHeld.has(code);
      const {down,duration}=edges.shift();
      if(duration!==null)releases[code]=duration;
      if(!edges.length)this.midiEdges.delete(code);
      const level=this.focused&&down;midiLevels.set(code,level);return level;
    };
    const shift = held('ShiftLeft') || held('ShiftRight');
    const command = held('ControlLeft') || held('ControlRight') || held('MetaLeft') || held('MetaRight');
    const alt = held('AltLeft') || held('AltRight');
    const edge=this.mouseQueue.shift();
    if(edge){if(edge.down)this.sampledButtons.add(edge.button);else this.sampledButtons.delete(edge.button);}
    const pointer=edge?.point??this.pointer;
    const left = this.focused && this.sampledButtons.has(0), right = this.focused && this.sampledButtons.has(2);
    const look = this.focused && !this.pointerMode && document.pointerLockElement === this.canvas ? [...this.delta] : [0, 0];
    const flight = {
      focused: this.focused, mobile: false,
      move: ['KeyW','KeyS','KeyA','KeyD','Space'].map(held).concat(shift),
      look, pointer_look: this.pointerMode ? [...this.delta] : [0,0],
      reset: held('KeyR'), pause: held('KeyP'), step: held('KeyN'), select: left,
      quit: false, boost: held('ControlLeft'), dig: held('KeyE') || held('KeyG') || (!this.pointerMode && left),
      tools: { slot: ['Digit1','Digit2','Digit3','Digit4'].findIndex(pressed), work: left, pour: right },
      tool_input: { held: left, rotate: right, drop: held('KeyG'), delta: alt ? [0,0] : look,
        twist: alt ? look[0] : 0, reach: alt ? look[1] : 0 },
      sit: held('KeyZ'), park_gate: held('KeyO'), npc_talk: held('KeyT'),
      glasses: { interact: held('KeyF'), equip: held('KeyB'), open: held('KeyE') },
      phone: { interact: held('KeyF'), focus: held('KeyR') },
      workstation: { panels: ['ArrowUp','ArrowDown','ArrowLeft','ArrowRight'].map(code=>held(code)||pressed(code)),
        all: held('Space'), expand: alt, overview: shift,
        editor: { focused: this.focused, pointer: this.focused ? [...pointer] : null,
          left, right, wheel: [...this.wheel], shift, command, alt,
          delete: held('Delete') || held('Backspace'), escape: pressed('Escape'),
          draw: held('KeyP'), paint: held('KeyB'), snap_toggle: held('KeyG'), tab: held('Tab'),
          enter: held('Enter'), enter_pressed: pressed('Enter'), home: held('Home'),
          undo:this.commands.has('undo'),redo:this.commands.has('redo'),
          create_range_pressed:this.commands.has('range'),loop_range_pressed:this.commands.has('loop'),
          deselect_pressed:this.commands.has('deselect'),split_clip_pressed:this.commands.has('split'),export:this.commands.has('export'),
          freeze_track_pressed:this.commands.has('freeze'),preamp_switch_pressed:this.commands.has('preamp'),preamp_switch:held('KeyZ')&&!command&&!shift&&!alt,
          select_all: command && held('KeyA'), arrows: ['ArrowLeft','ArrowRight','ArrowUp','ArrowDown'].map(held),
          numbers: ['Digit1','Digit2','Digit3','Digit4','Digit5'].map(held), record: held('KeyR')&&!command&&!held('AltLeft')&&!held('AltRight'),
          security_camera:{cycle:held('KeyC'),cycle_pressed:pressed('KeyC'),next_camera:held('KeyV'),next_camera_pressed:pressed('KeyV'),pan:['KeyA','KeyD','KeyW','KeyS'].map(held)},
          computer_midi:{full:FULL_KEYS.map(midiHeld),keys:MIDI_NOTE_KEYS.map(midiHeld),octave:MIDI_OCTAVE_KEYS.map(midiHeld),release_ms:MIDI_NOTE_KEYS.map(code=>releases[code]??null),cancelled:this.cancelled},
          key_events:true,browser_keys:this.keyEvents,transport_pointer_events:this.pointerEvents,enter_modifiers:(shift?1:0)|(command?2:0)|(alt?4:0),
          transport_toggle_pressed:pressed('Space'),transport_toggle_timeline_pressed:pressed('Space'),
          transport_pointer_cancelled: this.cancelled,
        } },
    };
    if (flight.tools.slot < 0) flight.tools.slot = null;
    const result = { keys: [held('Space'), pressed('Escape'), held('KeyQ')], flight };
    this.presses.clear(); this.commands.clear();this.keyEvents=[];this.pointerEvents=[];this.delta = [0,0]; this.wheel = [0,0]; this.cancelled = false;
    return result;
  }
  dispose() { this.reset(); this.listeners.splice(0).forEach(remove => remove()); }
}

import test from 'node:test';
import assert from 'node:assert/strict';
import {PauseSurface} from './PauseSurface.mjs';

class Element extends EventTarget {
  constructor(tag){super();this.tag=tag;this.style={};this.children=[];this.attributes={};}
  append(...nodes){this.children.push(...nodes);}
  replaceChildren(...nodes){this.children=[...nodes];}
  setAttribute(k,v){this.attributes[k]=v;}
  focus(){this.focused=true;}
  remove(){this.removed=true;}
  getBoundingClientRect(){return {left:parseFloat(this.style.left)||0,top:parseFloat(this.style.top)||0,width:parseFloat(this.style.width)||400,height:parseFloat(this.style.height)||300};}
}
const frame={heading:'PAUSED',rows:[{label:'BACK TO WORKSTATION',action:1,rect:[10,40,380,38],selected:true,enabled:true}],clip:[0,40,400,200],logo:[0,0,20,20],brand:[0,20,400,20],title:[0,20,400,20],help:'',help_rect:[0,0,1,1],footer:[0,260,400,20],notice:''};
function fixture(){
  const old=globalThis.document;globalThis.document={body:new Element('body'),createElement:tag=>new Element(tag)};
  const canvas={clientWidth:800,clientHeight:600,focus(){this.focused=true;},getBoundingClientRect(){return {left:10,top:20,width:400,height:300};}};
  const surface=new PauseSurface(canvas);surface.set(true,frame);
  return {surface,canvas,restore(){surface.dispose();globalThis.document=old;}};
}
function emit(element,type,fields){const e=new Event(type,{cancelable:true});for(const [k,v] of Object.entries(fields))Object.defineProperty(e,k,{value:v});element.dispatchEvent(e);return e;}

test('surface forwards logical pointer coordinates without selecting an action',()=>{
  const f=fixture();try{
    emit(f.surface.element,'pointerdown',{clientX:110,clientY:70});
    assert.deepEqual(f.surface.take(),[{type:'pointer',x:200,y:100}]);
    assert.deepEqual(f.surface.take(),[]);
  }finally{f.restore();}
});
test('surface bounds raw input and clears it when hidden',()=>{
  const f=fixture();try{
    for(let i=0;i<40;i++)emit(f.surface.element,'keydown',{code:'ArrowDown',repeat:false});
    const events=f.surface.take();assert.equal(events.length,32);assert.ok(events.every(e=>e.type==='key'&&e.key==='down'&&!('action' in e)));
    emit(f.surface.element,'keydown',{code:'Escape',repeat:true});
    f.surface.set(false,null);assert.deepEqual(f.surface.take(),[]);assert.equal(f.canvas.focused,true);
  }finally{f.restore();}
});
test('surface renders supplied rows instead of maintaining a browser-specific menu',()=>{
  const f=fixture();try{
    const clip=f.surface.element.children.find(e=>e.children.some(child=>child.tag==='button'));
    const offset=f.surface.strips[0].style.left;
    f.surface.set(true,{...frame,animation_seconds:1});
    assert.notEqual(f.surface.strips[0].style.left,offset);
    assert.ok(f.surface.element.children.includes(clip));
    assert.equal(clip.children[0].textContent,'BACK TO WORKSTATION');
    assert.equal(clip.children[0].attributes['aria-disabled'],'false');
    f.surface.set(true,{...frame,rows:[{...frame.rows[0],label:'A DIFFERENT SHARED ROW',enabled:false}]});
    const changed=f.surface.element.children.find(e=>e.children.some(child=>child.tag==='button'));
    assert.equal(changed.children[0].textContent,'A DIFFERENT SHARED ROW');
    assert.equal(changed.children[0].attributes['aria-disabled'],'true');
  }finally{f.restore();}
});

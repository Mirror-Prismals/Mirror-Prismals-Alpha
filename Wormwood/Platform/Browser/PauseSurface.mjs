// Draw the shared Rust menu frame and forward raw input. No page definitions,
// action IDs, selection, hit testing or navigation belong in this adapter.
export class PauseSurface {
  constructor(canvas) {
    this.canvas=canvas;this.events=[];this.signature='';this.visible=false;
    this.element=document.createElement('div');this.element.tabIndex=0;
    this.element.setAttribute('role','dialog');this.element.setAttribute('aria-label','Mirror pause menu');
    this.element.style.cssText='position:fixed;z-index:1000;background:rgba(4,4,4,.78);outline:none;overflow:hidden;font-family:"Mirror Interface",sans-serif';
    this.element.hidden=true;document.body.append(this.element);
    this.element.addEventListener('pointerdown',e=>{
      const rect=this.element.getBoundingClientRect();this.element.focus();
      this.enqueue({type:'pointer',x:(e.clientX-rect.left)*canvas.clientWidth/Math.max(1,rect.width),y:(e.clientY-rect.top)*canvas.clientHeight/Math.max(1,rect.height)});
    });
    this.element.addEventListener('wheel',e=>{
      e.preventDefault();this.enqueue({type:'scroll',delta:e.deltaY*(e.deltaMode===1?16:e.deltaMode===2?canvas.clientHeight:1)});
    },{passive:false});
    this.element.addEventListener('keydown',e=>{
      const key=({Escape:'escape',Comma:'comma',ArrowUp:'up',ArrowDown:'down',ArrowLeft:'left',ArrowRight:'right',Enter:'enter',Space:'space'})[e.code];
      if(key){e.preventDefault();e.stopPropagation();this.enqueue({type:'key',key,repeat:e.repeat,modified:e.shiftKey||e.ctrlKey||e.metaKey||e.altKey});}
    });
  }
  enqueue(event){if(this.visible&&this.events.length<32)this.events.push(event);}
  take(){return this.events.splice(0);}
  set(visible,frame){
    const opened=visible&&!this.visible;this.visible=!!visible;this.element.hidden=!visible;
    if(!visible){this.events.length=0;this.signature='';this.canvas.focus();return;}
    const bounds=this.canvas.getBoundingClientRect();
    Object.assign(this.element.style,{left:`${bounds.left}px`,top:`${bounds.top}px`,width:`${bounds.width}px`,height:`${bounds.height}px`});
    const signature=JSON.stringify([bounds.width,bounds.height,frame]);
    if(signature!==this.signature){this.signature=signature;this.paint(frame);}
    if(opened)this.element.focus();
  }
  paint(frame){
    this.element.replaceChildren();
    const scaleX=this.canvas.getBoundingClientRect().width/Math.max(1,this.canvas.clientWidth);
    const scaleY=this.canvas.getBoundingClientRect().height/Math.max(1,this.canvas.clientHeight);
    const place=(node,r,origin=[0,0])=>{
      Object.assign(node.style,{position:'absolute',left:`${(r[0]-origin[0])*scaleX}px`,top:`${(r[1]-origin[1])*scaleY}px`,width:`${r[2]*scaleX}px`,height:`${r[3]*scaleY}px`,boxSizing:'border-box'});
    };
    const text=(value,r,size,parent=this.element,origin=[0,0])=>{
      const node=document.createElement('div');node.textContent=value;place(node,r,origin);
      Object.assign(node.style,{color:'white',fontSize:`${size*scaleY}px`,textAlign:'center',whiteSpace:'pre-line',pointerEvents:'none'});parent.append(node);return node;
    };
    const logo=document.createElement('img');logo.src=new URL('./assets/Procedures/Assets/PauseMenu/title_logo.png',import.meta.url).href;logo.alt='Mirror';place(logo,frame.logo);logo.style.pointerEvents='none';this.element.append(logo);
    text('prismals',frame.brand,28).style.color='#2eff52';text(frame.heading,frame.title,26);
    const clip=document.createElement('div');place(clip,frame.clip);clip.style.overflow='hidden';this.element.append(clip);
    for(const row of frame.rows){
      const button=document.createElement('button');button.type='button';button.tabIndex=-1;
      button.textContent=row.label;button.setAttribute('aria-disabled',String(!row.enabled));
      place(button,row.rect,frame.clip);
      Object.assign(button.style,{fontFamily:'inherit',fontSize:`${24*scaleY}px`,border:'none',borderTop:'2px solid #ffffff99',background:row.selected?'#f5f0e0':'#e6e0d4',color:row.enabled?'#1f1f1f':'#737373',boxShadow:'0 4px #cfc7b8',padding:'3px 4px'});
      clip.append(button);
    }
    text(frame.help,frame.help_rect,22,clip,frame.clip);text(frame.notice,frame.footer,18);
  }
  dispose(){this.element.remove();this.events.length=0;}
}

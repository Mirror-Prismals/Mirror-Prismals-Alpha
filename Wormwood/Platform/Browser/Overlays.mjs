// Render the same inexpensive, unlit overlay packets as the native surface.
// Pointer handling remains entirely in the existing Rust workstation controls.
export class Overlays {
 constructor(canvas){
  this.game=canvas;this.canvas=document.createElement('canvas');this.canvas.style.cssText='position:absolute;inset:0;width:100%;height:100%;pointer-events:none';canvas.after(this.canvas);this.ctx=this.canvas.getContext('2d');this.surface={};this.ghost=null;this.range=null;this.picker=null;
 }
 set(op,value){if(op===17)this.surface=value;if(op===18)this.ghost=value;if(op===19)this.range=value;if(op===22)this.picker=value;this.draw();}
 draw(){
  const c=this.canvas,g=this.game;if(c.width!==g.width)c.width=g.width;if(c.height!==g.height)c.height=g.height;
  const x=this.ctx;x.clearRect(0,0,c.width,c.height);x.save();x.scale(c.width/g.clientWidth,c.height/g.clientHeight);
  for(const group of this.surface?.groups??[]){
   x.save();if(group.clip?.length===4){x.beginPath();x.rect(...group.clip);x.clip();}
   for(const face of [...(group.faces??[]),...(group.browser_faces??[])]){if(!face.rect)continue;x.fillStyle=face.color?`rgba(${face.color.join(',')},${face.alpha??1})`:face.selected?'#265b78bb':'#e6dfd311';x.fillRect(...face.rect);}
   for(const g of group.gradients??[]){const [a,b,w,h]=g.rect;const [tl,tr,br,bl]=g.colors;const vertical=tl.every((v,i)=>v===tr[i]);const gradient=x.createLinearGradient(a,b,vertical?a:a+w,vertical?b+h:b);gradient.addColorStop(0,`rgba(${tl.join(',')})`);gradient.addColorStop(1,`rgba(${(vertical?bl:tr).join(',')})`);x.fillStyle=gradient;x.fillRect(a,b,w,h);}
   for(const label of group.labels??[]){
    if(!label.rect)continue;const [a,b,w,h]=label.rect;if(!Number.isFinite(a+b+w+h)||w<=0||h<=0)continue;
    x.save();x.beginPath();x.rect(a,b,w,h);x.clip();x.font=`${label.size??12}px "Mirror Interface",sans-serif`;x.textBaseline='middle';x.textAlign=label.center?'center':'left';x.fillStyle=`rgb(${(label.selected?[143,184,255]:(group.browser_faces?.length?[240,235,225]:(label.color??[240,235,225]))).join(',')})`;
    const text=(label.text??'').toUpperCase();const measured=x.measureText(text).width;
    // Native labels retain their font proportions; fit only when necessary.
    if(measured>w&&measured>0)x.font=`${(label.size??12)*w/measured}px "Mirror Interface",sans-serif`;
    if(label.reference_position&&Number.isFinite(label.baseline)){x.textBaseline='alphabetic';x.textAlign='left';x.fillText(label.text??'',label.reference_position[0],label.baseline);}
    else{x.fillText(text,label.center?a+w/2:a,b+h/2);}x.restore();
   }
   x.restore();
  }
  if(this.range?.rect){x.strokeStyle='#ffffff';x.strokeRect(...this.range.rect);}
  const anchor=this.ghost?.position??this.ghost?.rect;
  if(anchor&&this.ghost?.text){x.font='16px "Mirror Interface",sans-serif';x.fillStyle='#ece8df';x.fillText(this.ghost.text,anchor[0],anchor[1]);}
  x.restore();
 }
 clear(){this.surface={};this.ghost=this.range=this.picker=null;this.draw();}
}

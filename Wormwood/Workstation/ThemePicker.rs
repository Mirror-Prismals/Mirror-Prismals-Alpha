//! Continuous HSV picker, using the same unlit overlay and captured pointer input.
use serde_json::{Value,json};
#[derive(Default)]
pub(crate) struct Picker {h:f64,s:f64,v:f64,part:Option<bool>}
impl Picker {
 pub fn set(&mut self,c:[u8;3]){let c=c.map(|n|n as f64/255.);let max=c.into_iter().fold(0.,f64::max);let min=c.into_iter().fold(1.,f64::min);let d=max-min;self.v=max;self.s=if max>0.{d/max}else{0.};if d>0.{self.h=(if max==c[0]{(c[1]-c[2])/d}else if max==c[1]{2.+(c[2]-c[0])/d}else{4.+(c[0]-c[1])/d}).rem_euclid(6.)/6.;}}
 pub fn cancel(&mut self){self.part=None;}
 pub fn color(&self)->[u8;3]{rgb(self.h,self.s,self.v)}
 pub fn input(&mut self,p:[f64;2],down:bool,pressed:bool,rect:[f64;4])->Option<[u8;3]>{
  let [x,y,w,h]=rect;let hue=[x,y+h+8.,w,18.];let hit=|r:[f64;4]|p[0]>=r[0]&&p[0]<r[0]+r[2]&&p[1]>=r[1]&&p[1]<r[1]+r[3];
  if pressed{self.part=if hit(rect){Some(false)}else if hit(hue){Some(true)}else{None};}
  if !down{self.part=None;return None;}
  match self.part {Some(true)=>self.h=((p[0]-x)/w).clamp(0.,1.),Some(false)=>{self.s=((p[0]-x)/w).clamp(0.,1.);self.v=(1.-(p[1]-y)/h).clamp(0.,1.);},None=>return None}Some(self.color())
 }
 pub fn accessibility(&self,r:[f64;4])->Vec<Value>{let [x,y,w,h]=r;vec![
  super::localization::slider("color-hue","Hue",[x,y+h+8.,w,18.],self.h,true),
  super::localization::slider("color-saturation","Saturation",[x,y+h*(1.-self.v)-2.,w,4.],self.s,true),
  super::localization::slider("color-brightness","Brightness",[x+w*self.s-2.,y,4.,h],self.v,false)]}
 pub fn draw(&self,r:[f64;4])->Vec<Value>{let [x,y,w,h]=r;let mut faces=Vec::new();
  for row in 0..16{for col in 0..24{faces.push(json!({"rect":[x+w*col as f64/24.,y+h*row as f64/16.,w/24.+0.5,h/16.+0.5],"color":rgb(self.h,col as f64/23.,1.-row as f64/15.),"radius":0.,"alpha":1.}));}}
  for i in 0..48{faces.push(json!({"rect":[x+w*i as f64/48.,y+h+8.,w/48.+0.5,18.],"color":rgb(i as f64/47.,1.,1.),"radius":0.,"alpha":1.}));}
  for r in [[x+w*self.s-3.,y+h*(1.-self.v)-3.,6.,6.],[x+w*self.h-2.,y+h+7.,4.,20.]]{faces.push(json!({"rect":r,"color":[255,255,255],"radius":2.,"alpha":1.}));}faces
 }
}
fn rgb(h:f64,s:f64,v:f64)->[u8;3]{let h=h*6.;let m=v*(1.-s);let c=v-m;let x=c*(1.-((h%2.)-1.).abs());let a=match h.floor()as usize%6{0=>[c,x,0.],1=>[x,c,0.],2=>[0.,c,x],3=>[0.,x,c],4=>[x,0.,c],_=>[c,0.,x]};a.map(|n|((n+m)*255.).round().clamp(0.,255.)as u8)}

//! Bounded visual control-thread editor. Markers are a plan view, not a new optics pass.
use super::*;
type Rect = [f64;4];
#[derive(Default)]
pub(super) struct State {
 pub popup: bool,
 drag: Option<(usize,bool,[f64;2])>,
 unlinked: bool,
 color: bool,
 param_drag: Option<(usize,Rect)>,
 presets: Vec<(String,Value)>,
 preset: usize,
 pub(super) energy: bool,
}
const PARAMS:[(&str,&str,f64,f64,f64);16]=[
 ("x","Fixture X",-3.,3.,0.05),("y","Fixture Y",-3.,3.,0.05),("z","Fixture depth",0.05,3.,0.05),
 ("target_x","Aim X",-3.,3.,0.05),("target_y","Aim Y",-3.,3.,0.05),("target_z","Aim depth",-3.,3.,0.05),
 ("intensity","Intensity",0.,20.,0.1),("beam_angle","Beam angle",5.,175.,1.),("edge","Soft edge",0.001,1.,0.025),
 ("focus","Gobo defocus",0.,1.,0.025),("rotation","Gobo rotation",0.,360.,5.),("gobo_scale","Gobo scale",1.,32.,1.),
 ("red","Red",0.,1.,0.025),("green","Green",0.,1.,0.025),("blue","Blue",0.,1.,0.025),("gobo","Gobo",0.,3.,1.)];
fn number(l:&Value,key:&str)->f64 { l[key].as_f64().unwrap_or(match key {"z"=>1.,"beam_angle"=>100.,"intensity"=>4.,"edge"=>0.4,"red"|"green"|"blue"=>1.,"gobo_scale"=>8.,_=>0.}) }
pub(super) fn validate_lights(lights:&[Value])->Result<(),String>{
 if lights.len()>MAX_STAGE_LIGHTS{return Err("At most 16 stage lights".into());}
 for l in lights {
  if !l.is_object(){return Err("Invalid stage light".into());}
  if !l["enabled"].is_null()&&!l["enabled"].is_boolean(){return Err("Invalid light enabled flag".into());}
  for (key,_,min,max,_) in PARAMS {if !l[key].is_null(){let v=l[key].as_f64().filter(|v|v.is_finite()).ok_or("Invalid light number")?;
   // Existing authored negative fixture depths remain loadable; new drags use the positive side.
   let min=if key=="z"{-3.}else{min};
   if v<min||v>max{return Err(format!("Stage light {key} is outside its range"));}
  }}
 }
 Ok(())
}
fn new_light()->Value {json!({"enabled":true,"x":0.,"y":0.,"z":1.,"target_x":0.,"target_y":0.,"target_z":0.,"red":1.,"green":0.84,"blue":0.67,"intensity":1.1,"beam_angle":76.,"edge":0.35,"focus":0.,"rotation":0.,"gobo":0,"gobo_scale":8.})}
fn frame(view:Viewport)->Rect {[12.,96.,(view.width-376.).max(120.),(view.height-158.).max(120.)]}
fn scale(r:Rect)->f64 {(r[2]/6.5).min(r[3]/6.5)}
fn project(r:Rect,p:[f64;2])->[f64;2]{[r[0]+r[2]*0.5+p[0]*scale(r),r[1]+r[3]*0.5-p[1]*scale(r)]}
fn unproject_raw(r:Rect,p:[f64;2])->[f64;2]{[(p[0]-r[0]-r[2]*0.5)/scale(r),(r[1]+r[3]*0.5-p[1])/scale(r)]}
fn unproject(r:Rect,p:[f64;2])->[f64;2]{unproject_raw(r,p).map(|v|v.clamp(-3.,3.))}
fn point(l:&Value,aim:bool)->[f64;2]{if aim{[number(l,"target_x"),number(l,"target_y")]}else{[number(l,"x"),number(l,"y")]}}
fn move_marker(l:&mut Value,aim:bool,p:[f64;2],linked:bool){
 let old=point(l,aim);let keys=if aim{["target_x","target_y"]}else{["x","y"]};
 for j in 0..2 {l[keys[j]]=json!(p[j]);}
 if !aim&&linked {for(j,key)in ["target_x","target_y"].iter().enumerate(){l[*key]=json!((number(l,key)+p[j]-old[j]).clamp(-3.,3.));}}
}
fn set_parameter(l:&mut Value,index:usize,value:f64,linked:bool){
 let(key,_,min,max,_)=PARAMS[index];let value=value.clamp(min,max);
 if index<2 {let mut p=point(l,false);p[index]=value;move_marker(l,false,p,linked);}else{l[key]=json!(if key=="gobo"{value.round()}else{value});}
}
fn hue(h:f64)->[u8;3]{let h=h.rem_euclid(1.)*6.;let x=1.-((h%2.)-1.).abs();let c=match h as usize{0=>[1.,x,0.],1=>[x,1.,0.],2=>[0.,1.,x],3=>[0.,x,1.],4=>[x,0.,1.],_=>[1.,0.,x]};c.map(|v|(v*215.+40.)as u8)}
fn marker_color(z:f64,aim:bool)->[u8;3]{let shift=(z/3.).clamp(-1.,1.)*0.10;hue(if aim{shift}else{0.5+shift})}
fn face(f:&mut Vec<Value>,r:Rect,c:[u8;3],a:f64,radius:f64){f.push(json!({"rect":r,"color":c,"alpha":a,"radius":radius}));}
fn label(l:&mut Vec<Value>,r:Rect,s:impl Into<String>,size:f64,c:[u8;3]){l.push(json!({"rect":r,"text":s.into(),"size":size,"color":c,"center":true}));}
fn line(f:&mut Vec<Value>,a:[f64;2],b:[f64;2],color:[u8;3]) {let n=(((a[0]-b[0]).hypot(a[1]-b[1])/4.).ceil()as usize).clamp(1,64);for i in 0..=n {let t=i as f64/n as f64;face(f,[a[0]+(b[0]-a[0])*t-1.,a[1]+(b[1]-a[1])*t-1.,2.,2.],color,0.65,1.);}}
fn ring(f:&mut Vec<Value>,p:[f64;2],radius:f64,c:[u8;3]){for i in 0..40{let a=i as f64*std::f64::consts::TAU/40.;face(f,[p[0]+a.cos()*radius-1.5,p[1]+a.sin()*radius-1.5,3.,3.],c,1.,1.5);}}
fn energy(lights:&[Value],p:[f64;2])->f64 {
 let mut energy=0.;
 for l in lights.iter().filter(|l|l["enabled"]!=false){
  let source=[number(l,"x"),number(l,"y"),number(l,"z")];let ray=[p[0]-source[0],p[1]-source[1],-source[2]];
  let axis=[number(l,"target_x")-source[0],number(l,"target_y")-source[1],number(l,"target_z")-source[2]];
  let d=ray.iter().map(|v|v*v).sum::<f64>().sqrt().max(0.001);let len=axis.iter().map(|v|v*v).sum::<f64>().sqrt().max(0.000001);
  let cone=ray.iter().zip(axis).map(|(a,b)|a*b).sum::<f64>()/(d*len);let outer=(number(l,"beam_angle").to_radians()*0.5).cos();let inner=outer+(1.-outer)*number(l,"edge").max(0.001);let t=((cone-outer)/(inner-outer)).clamp(0.,1.);
  // An inexpensive open-beam envelope for the editing diagram; gobos remain visible in the real DAW.
  energy+=(0.2126*number(l,"red")+0.7152*number(l,"green")+0.0722*number(l,"blue"))*number(l,"intensity")*t*t*(3.-2.*t)*(source[2]/d).max(0.)/(1.+d*d);
 }
 energy
}
fn spectrum(v:f64)->[u8;3]{let t=(v/2.).clamp(0.,1.);let stops=[[22.,12.,60.],[40.,60.,190.],[0.,185.,200.],[80.,220.,80.],[255.,210.,25.],[255.,35.,20.]];let x=t*5.;let i=(x.floor()as usize).min(4);std::array::from_fn(|j|(stops[i][j]+(stops[i+1][j]-stops[i][j])*(x-i as f64))as u8)}
fn save_rig(folder:&std::path::Path,rig:&Value)->Result<String,String>{
 use std::io::Write;
 let bytes=serde_json::to_vec_pretty(rig).map_err(|e|e.to_string())?;
 for i in 1..=1024 {
  let name=format!("Light Rig {i}");let path=folder.join(format!("{name}.json"));
  let mut file=match std::fs::OpenOptions::new().write(true).create_new(true).open(&path){Ok(f)=>f,Err(e)if e.kind()==std::io::ErrorKind::AlreadyExists=>continue,Err(e)=>return Err(e.to_string())};
  if let Err(e)=file.write_all(&bytes).and_then(|_|file.sync_all()){let _=std::fs::remove_file(path);return Err(e.to_string());}
  return Ok(name);
 }
 Err("Lighting preset library is full".into())
}
impl Editor {
 fn rig_value(&self)->Value {json!({"format":"mirror_stage_lights","version":1,"lights":self.design.lightbox,"ambient":self.design.stage_ambient,"stage_enabled":self.design.stage_enabled,"baked_shading":self.design.baked_shading})}
 fn apply_rig(&mut self,name:String,v:&Value)->Result<(),String>{
  if v["format"]!="mirror_stage_lights"||v["version"]!=1{return Err("Unsupported lighting preset".into());}
  let lights=v["lights"].as_array().ok_or("Missing lights")?;validate_lights(lights)?;
  let ambient=v["ambient"].as_f64().filter(|v|v.is_finite()&&(0. ..=2.).contains(v)).ok_or("Invalid ambient brightness")?;
  let enabled=v["stage_enabled"].as_bool().ok_or("Invalid stage flag")?;let baked=v["baked_shading"].as_bool().ok_or("Invalid shading flag")?;
  self.design.lightbox=lights.clone();self.design.stage_ambient=ambient as f32;self.design.stage_enabled=enabled;self.design.baked_shading=baked;self.design.light_preset=name;self.light_selected=0;self.stage.popup=!lights.is_empty();self.stage.color=false;Ok(())
 }
 pub(super) fn reload_light_presets(&mut self){
  self.stage.presets.clear();
  let root=super::super::cardinal_theme::root();
  let bundled=root.join("Art/AudioWorkstation/LightRigs");
  let user=super::super::settings::preferences_path().and_then(|p|p.parent().map(|p|p.join("LightRigs")));
  for folder in std::iter::once(bundled).chain(user){if let Ok(files)=std::fs::read_dir(folder){for p in files.flatten().map(|f|f.path()).take(128){
   if p.extension().is_none_or(|e|e!="json"){continue;}let Ok(bytes)=std::fs::read(&p)else{continue};if bytes.len()>65536{continue;}
   let Ok(v)=serde_json::from_slice::<Value>(&bytes)else{continue};let name=p.file_stem().unwrap_or_default().to_string_lossy().to_string();
   let mut probe=Editor::default();if probe.apply_rig(name.clone(),&v).is_ok(){self.stage.presets.push((name,v));}
  }}}
  self.stage.presets.sort_by(|a,b|a.0.cmp(&b.0));self.stage.preset=self.stage.presets.iter().position(|p|p.0==self.design.light_preset).unwrap_or(0);
 }
 fn save_light_preset(&mut self)->Result<(),String>{
  let folder=super::super::settings::preferences_path().and_then(|p|p.parent().map(|p|p.join("LightRigs"))).ok_or("Settings unavailable")?;
  std::fs::create_dir_all(&folder).map_err(|e|e.to_string())?;
  let name=save_rig(&folder,&self.rig_value())?;
  self.design.light_preset=name;self.reload_light_presets();Ok(())
 }
 fn light_buttons(&self,view:Viewport)->Vec<(Rect,String,usize)>{
  let x=(view.width-348.).max(0.);let w=336.;let mut b=vec![];
  let rows=if self.stage.popup{31.}else{12.};let h=((view.height-105.)/rows).clamp(10.,25.);
  let mut push=|text:String,id:usize|{let i=b.len();b.push(([x+6.,58.+i as f64*h,w-12.,h-2.],text,id));};
  push("Back to appearance".into(),0);push("Save as new theme".into(),1);
  push(format!("Stage lights: {}",if self.design.stage_enabled{"On"}else{"Off"}),2);
  push(format!("Baked shading: {}",if self.design.baked_shading{"On"}else{"Off"}),3);
  push(format!("Ambient brightness: {:.2}",self.design.stage_ambient),4);
  push(format!("Move fixture + aim together: {}",if self.stage.unlinked{"Off"}else{"On"}),5);
  push(format!("Energy diagram: {}",if self.stage.energy{"On"}else{"Off"}),6);
  push(format!("Add light ({}/16)",self.design.lightbox.len()),7);
  push(format!("Next lighting preset: {}",if self.design.light_preset.is_empty(){"Custom"}else{&self.design.light_preset}),8);
  push("Previous lighting preset".into(),9);push("Save lighting preset".into(),10);
  if self.stage.popup {if let Some(l)=self.design.lightbox.get(self.light_selected){
   push(format!("Light {}: {}",self.light_selected+1,if l["enabled"]==false{"Off"}else{"On"}),11);
   push("Reset aim beneath fixture".into(),12);push("Remove selected light".into(),13);push("Color picker".into(),14);
   for (i,(key,title,_,_,_))in PARAMS.iter().enumerate(){let value=if *key=="gobo"{["Open","Stripes","Dots","Window"][number(l,key).clamp(0.,3.)as usize].into()}else{format!("{:.2}",number(l,key))};push(format!("{title}: {value}"),20+i);}
  }}
  b
 }
 pub(super) fn update_lights(&mut self,input:&Input,view:Viewport,pressed:bool)->bool {
  if input.undo {if let Some(d)=self.undo.pop(){self.redo.push(self.design.clone());self.design=d;self.publish();}}
  if input.redo {if let Some(d)=self.redo.pop(){self.undo.push(self.design.clone());self.design=d;self.publish();}}
  if !input.left {self.stage.drag=None;self.stage.param_drag=None;}
  let Some(p)=input.pointer else{return true};
  if self.stage.color {
   let r=[(view.width-632.).max(12.),110.,260.,150.];
   if pressed{self.checkpoint();}
   if let Some(c)=self.color_picker.input(p,input.left,pressed,r){if let Some(l)=self.design.lightbox.get_mut(self.light_selected){for(i,key)in ["red","green","blue"].iter().enumerate(){l[*key]=json!(c[i]as f64/255.);}self.design.light_preset.clear();self.publish();}}
   if pressed&&!contains([r[0],r[1],r[2],r[3]+32.],p){self.stage.color=false;self.color_picker.cancel();}return true;
  }
  if let Some((index,rect))=self.stage.param_drag {if input.left {
   let(_,_,min,max,_)=PARAMS[index];let value=min+(max-min)*((p[0]-rect[0])/rect[2]).clamp(0.,1.);
   if let Some(l)=self.design.lightbox.get_mut(self.light_selected){set_parameter(l,index,value,!self.stage.unlinked);self.design.light_preset.clear();self.publish();}
   return true;
  }}
  if let Some((rect,_,action))=self.light_buttons(view).into_iter().find(|(r,_,_)|contains(*r,p)) {
   if pressed||input.wheel[1]!=0. {let dir=if input.right||input.wheel[1]<0.{-1.}else{1.};
    if !matches!(action,0|1|5|6|10|14){self.checkpoint();}
    match action {
     0=>{self.light_page=false;self.stage.drag=None;},1=>self.save_requested=true,
     2=>self.design.stage_enabled^=true,3=>self.design.baked_shading^=true,
     4=>self.design.stage_ambient=(self.design.stage_ambient+dir as f32*0.05).clamp(0.,2.),
     5=>self.stage.unlinked^=true,6=>self.stage.energy^=true,
     7=>{if self.design.lightbox.len()<MAX_STAGE_LIGHTS{self.design.lightbox.push(new_light());self.light_selected=self.design.lightbox.len()-1;self.stage.popup=true;}},
     8|9=>{let n=self.stage.presets.len();if n>0{self.stage.preset=if action==8{(self.stage.preset+1)%n}else{(self.stage.preset+n-1)%n};let(name,v)=self.stage.presets[self.stage.preset].clone();if let Err(e)=self.apply_rig(name,&v){self.notice=Some(e);}}},
     10=>{self.notice=Some(match self.save_light_preset(){Ok(())=>"Lighting preset saved; available in every theme".into(),Err(e)=>e});},
     11=>{if let Some(l)=self.design.lightbox.get_mut(self.light_selected){l["enabled"]=json!(l["enabled"]==false);}},
     12=>{if let Some(l)=self.design.lightbox.get_mut(self.light_selected){l["target_x"]=l["x"].clone();l["target_y"]=l["y"].clone();l["target_z"]=json!(0.);}},
     13=>{if self.light_selected<self.design.lightbox.len(){self.design.lightbox.remove(self.light_selected);}self.light_selected=self.light_selected.min(self.design.lightbox.len().saturating_sub(1));self.stage.popup=!self.design.lightbox.is_empty();},
     14=>{if let Some(l)=self.design.lightbox.get(self.light_selected){self.color_picker.set([number(l,"red"),number(l,"green"),number(l,"blue")].map(|v|(v*255.)as u8));self.stage.color=true;}},
     20..=35=>{let index=action-20;if let Some(l)=self.design.lightbox.get_mut(self.light_selected){let(key,_,min,max,step)=PARAMS[index];let value=if input.left&&pressed{self.stage.param_drag=Some((index,rect));min+(max-min)*((p[0]-rect[0])/rect[2]).clamp(0.,1.)}else{number(l,key)+step*dir};set_parameter(l,index,value,!self.stage.unlinked);}},_=>{}
    }
    if matches!(action,2..=4|7|11..=13|20..=35){self.design.light_preset.clear();}
    self.publish();
   }return true;
  }
  let r=frame(view);
  if let Some((i,aim,old))=self.stage.drag {if input.left{let here=unproject(r,p);let previous=unproject(r,old);let current=point(&self.design.lightbox[i],aim);let pos=std::array::from_fn(|j|(current[j]+here[j]-previous[j]).clamp(-3.,3.));move_marker(&mut self.design.lightbox[i],aim,pos,!self.stage.unlinked);self.stage.drag=Some((i,aim,p));self.design.light_preset.clear();self.publish();}return true;}
  let hit=self.design.lightbox.iter().enumerate().flat_map(|(i,l)|[false,true].map(move|aim|{let q=project(r,point(l,aim));let distance=(p[0]-q[0]).hypot(p[1]-q[1]);let radius=if aim{10.}else{22.};(i,aim,distance,radius)})).filter(|(_,_,d,r)|*d<=*r).min_by(|a,b|(a.2+if a.1{0.}else{12.}).partial_cmp(&(b.2+if b.1{0.}else{12.})).unwrap());
  if let Some((i,aim,_,_))=hit {
   if pressed {self.light_selected=i;self.stage.popup=true;if input.left{self.checkpoint();self.stage.drag=Some((i,aim,p));}}
   if input.wheel[1]!=0. {self.checkpoint();let key=if aim{"target_z"}else{"z"};let l=&mut self.design.lightbox[i];l[key]=json!((number(l,key)+input.wheel[1].signum()*0.05).clamp(if aim{-3.}else{0.05},3.));self.design.light_preset.clear();self.publish();}
  }else if pressed&&contains(r,p){self.stage.popup=false;}
  true
 }
 pub(super) fn light_surface(&self,view:Viewport)->Value {
  let mut f=vec![];let mut labels=vec![];let r=frame(view);let x=(view.width-348.).max(0.);
  face(&mut f,[0.,0.,view.width,view.height],[12,17,23],0.97,0.);
  face(&mut f,r,[20,29,37],1.,6.);
  label(&mut labels,[12.,12.,view.width-24.,30.],"Stage Light Studio",23.,[235,242,245]);
  label(&mut labels,[12.,47.,(view.width-376.).max(100.),42.],"Cyan outer ring = fixture / red inner ring = aim. Hue shifts with depth. Wheel changes depth.",12.,[210,225,235]);
  if self.stage.energy {let cols=48;let rows=40;for iy in 0..rows{for ix in 0..cols{let p=[r[0]+(ix as f64+0.5)*r[2]/cols as f64,r[1]+(iy as f64+0.5)*r[3]/rows as f64];let energy=if self.design.stage_enabled{energy(&self.design.lightbox,unproject_raw(r,p))}else{0.};face(&mut f,[r[0]+ix as f64*r[2]/cols as f64,r[1]+iy as f64*r[3]/rows as f64,r[2]/cols as f64+0.5,r[3]/rows as f64+0.5],spectrum(energy),0.75,0.);}}}
  // Actual DAW panel silhouettes in the same 1.3-metre screen coordinate system.
  let bounds=shared().lock().unwrap().bounds;
  for b in bounds {if b[2]<=0.||b[3]<=0.{continue;}let mpp=1.3/view.height;let a=project(r,[(b[0]as f64-view.width*0.5)*mpp,(view.height*0.5-b[1]as f64)*mpp]);let br=project(r,[((b[0]+b[2])as f64-view.width*0.5)*mpp,(view.height*0.5-(b[1]+b[3])as f64)*mpp]);let color=[170,185,195];line(&mut f,a,[br[0],a[1]],color);line(&mut f,[br[0],a[1]],br,color);line(&mut f,br,[a[0],br[1]],color);line(&mut f,[a[0],br[1]],a,color);}
  for(i,l)in self.design.lightbox.iter().enumerate(){let source=project(r,point(l,false));let aim=project(r,point(l,true));let c=marker_color(number(l,"z"),false);let a=marker_color(number(l,"target_z"),true);
   line(&mut f,source,aim,c);ring(&mut f,source,19.,c);ring(&mut f,aim,8.,a);
   if self.stage.popup&&i==self.light_selected{ring(&mut f,source,23.,[255,255,255]);}
   label(&mut labels,[source[0]-12.,source[1]-40.,24.,18.],format!("{}",i+1),12.,if l["enabled"]==false{[115,120,125]}else{[245,245,245]});
  }
  label(&mut labels,[12.,view.height-58.,(view.width-376.).max(100.),48.],if self.stage.energy{"Energy: blue low / green-yellow medium / red high (2+). Open-beam luminance; excludes gobos, ambient and baked shading."}else{"Plan view fits all 16 lights. Drag outer ring to move fixture; inner ring to aim. Depth: cyan → blue / red → orange."},12.,[205,220,235]);
  face(&mut f,[x,48.,348.,view.height-48.],[22,32,42],0.98,6.);
  for(rect,text,id)in self.light_buttons(view){face(&mut f,rect,[44,61,75],0.98,4.);label(&mut labels,rect,text,(rect[3]-3.).clamp(8.,12.),[235,240,245]);if (20..=35).contains(&id){if let Some(l)=self.design.lightbox.get(self.light_selected){let(key,_,min,max,_)=PARAMS[id-20];let fraction=((number(l,key)-min)/(max-min)).clamp(0.,1.);face(&mut f,[rect[0],rect[1]+rect[3]-2.,rect[2]*fraction,2.],[65,185,215],1.,0.);}}}
  if self.stage.color{f.extend(self.color_picker.draw([(view.width-632.).max(12.),110.,260.,150.]));}
  if let Some(n)=&self.notice{label(&mut labels,[x+5.,view.height-40.,336.,36.],n,11.,[255,205,130]);}
  json!({"clip":[0.,0.,view.width,view.height],"faces":f,"labels":labels,"accessibility":self.light_buttons(view).iter().map(|(r,t,id)|if (20..=35).contains(id){let(key,_,min,max,_)=PARAMS[*id-20];let value=self.design.lightbox.get(self.light_selected).map(|l|(number(l,key)-min)/(max-min)).unwrap_or(0.);super::super::localization::slider(format!("stage-light-{id}"),t,*r,value,true)}else{super::super::localization::button(format!("stage-light-{id}"),t,*r)}).collect::<Vec<_>>()})
 }
}

#[cfg(test)]
mod tests {
 use super::*;
 fn view()->Viewport {Viewport{width:1280.,height:800.,canvas_scale:1.}}
 fn editor()->Editor {let mut e=Editor::default();e.open=true;e.light_page=true;e.design.lightbox=vec![new_light()];e.stage.popup=true;e}
 #[test]fn linked_fixture_drag_preserves_relative_aim_and_independent_aim_does_not_move_source(){
  let mut l=new_light();l["target_x"]=json!(0.3);move_marker(&mut l,false,[1.,-0.5],true);
  assert_eq!(point(&l,false),[1.,-0.5]);assert_eq!(point(&l,true),[1.3,-0.5]);
  move_marker(&mut l,true,[-1.,1.],true);assert_eq!(point(&l,false),[1.,-0.5]);
  move_marker(&mut l,false,[0.,0.],false);assert_eq!(point(&l,true),[-1.,1.]);
 }
 #[test]fn plan_projection_is_invertible_at_all_sixteen_fixture_positions(){
  let r=frame(view());for x in [-3.,-1.,1.,3.]{for y in [-3.,-1.,1.,3.]{let p=unproject(r,project(r,[x,y]));assert!((p[0]-x).abs()<1e-9&&(p[1]-y).abs()<1e-9);}}
 }
 #[test]fn actual_pointer_drag_selects_outer_fixture_and_inner_aim_independently(){
  let mut e=editor();let v=view();let center=project(frame(v),[0.,0.]);let edge=[center[0]+18.,center[1]];
  e.update_lights(&Input{pointer:Some(edge),left:true,..Default::default()},v,true);
  assert!(!e.stage.drag.unwrap().1);
  e.update_lights(&Input{pointer:Some([edge[0]+50.,edge[1]]),left:true,..Default::default()},v,false);
  assert_eq!(point(&e.design.lightbox[0],false),point(&e.design.lightbox[0],true));
  assert!(number(&e.design.lightbox[0],"x")>0.);
  e.stage.drag=None;let center=project(frame(v),point(&e.design.lightbox[0],true));
  e.update_lights(&Input{pointer:Some(center),left:true,..Default::default()},v,true);
  assert!(e.stage.drag.unwrap().1);let old=point(&e.design.lightbox[0],false);
  e.update_lights(&Input{pointer:Some([center[0]+40.,center[1]+20.]),left:true,..Default::default()},v,false);
  assert_eq!(point(&e.design.lightbox[0],false),old);assert_ne!(point(&e.design.lightbox[0],true),old);
 }
 #[test]fn preset_round_trip_keeps_lighting_and_does_not_replace_panel_design(){
  let mut source=editor();source.design.lightbox=vec![new_light();16];source.design.stage_ambient=0.75;source.design.baked_shading=false;
  let mut dest=editor();dest.design.panels[2].surface=6;dest.design.palette[0]=[0.2,0.4,0.6];
  dest.apply_rig("Test".into(),&source.rig_value()).unwrap();assert_eq!(dest.design.lightbox.len(),16);assert_eq!(dest.design.stage_ambient,0.75);assert!(!dest.design.baked_shading);
  assert_eq!(dest.design.panels[2].surface,6);assert_eq!(dest.design.palette[0],[0.2,0.4,0.6]);
  let mut invalid=source.rig_value();invalid["lights"][0]["x"]=json!(100000.);assert!(dest.apply_rig("bad".into(),&invalid).is_err());assert_eq!(dest.design.lightbox.len(),16);
 }
 #[test]fn sixteen_light_energy_surface_is_bounded_and_has_real_ui_payload(){
  let mut e=editor();e.design.lightbox=vec![new_light();16];e.stage.energy=true;
  let surface=e.light_surface(view());assert!(surface["faces"].as_array().unwrap().len()<8192);assert_eq!(surface["accessibility"].as_array().unwrap().len(),31);
  assert!(surface["labels"].as_array().unwrap().iter().any(|l|l["text"]=="Fixture depth: 1.00"));
  let mut group=surface.clone();group["browser_faces"]=group["faces"].clone();assert!(crate::workstation::plugin_surface::valid(&json!({"groups":[group]})));
 }
 #[test]fn isolated_downward_beam_is_radially_symmetric_and_overlap_adds(){
  let one=vec![new_light()];assert!((energy(&one,[0.2,0.])-energy(&one,[0.,0.2])).abs()<1e-9);
  assert!((energy(&[one[0].clone(),one[0].clone()],[0.2,0.])-energy(&one,[0.2,0.])*2.).abs()<1e-9);
 }
 #[test]fn parameter_drag_changes_depth_and_theme_serialization_embeds_the_rig(){
  let mut e=editor();let v=view();let rect=e.light_buttons(v).into_iter().find(|(_,_,id)|*id==22).unwrap().0;
  e.update_lights(&Input{pointer:Some([rect[0]+rect[2]*0.8,rect[1]+3.]),left:true,..Default::default()},v,true);
  assert!((number(&e.design.lightbox[0],"z")-2.41).abs()<1e-6);
  e.update_lights(&Input{pointer:Some([rect[0]+rect[2]*0.2,rect[1]+3.]),left:true,..Default::default()},v,false);
  assert!((number(&e.design.lightbox[0],"z")-0.64).abs()<1e-6);
  e.design.baked_shading=false;e.design.stage_ambient=0.8;e.design.light_preset="Portable".into();
  let loaded=Design::parse(&e.document()).unwrap();assert_eq!(loaded.light_preset,"Portable");assert!(!loaded.baked_shading);assert_eq!(loaded.stage_ambient,0.8);assert_eq!(loaded.lightbox,e.design.lightbox);
 }
 #[test]fn independent_preset_files_do_not_overwrite_and_reload_safely(){
  let folder=std::env::temp_dir().join(format!("mirror-light-rig-test-{}",crate::platform_runtime::process_id()));std::fs::create_dir_all(&folder).unwrap();
  let e=editor();let first=save_rig(&folder,&e.rig_value()).unwrap();let second=save_rig(&folder,&e.rig_value()).unwrap();assert_ne!(first,second);
  for name in [first,second]{let path=folder.join(format!("{name}.json"));let v=serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();let mut dest=editor();dest.apply_rig(name,&v).unwrap();std::fs::remove_file(path).unwrap();}let _=std::fs::remove_dir(folder);
 }
}

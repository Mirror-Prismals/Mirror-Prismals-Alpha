//! First Prismal encounter. Entity ownership and cutscene work originate at layer five.
use crate::{audio::{V,add,sub,mul,length,unit},host::Host,theatre::laboratory::Site};
use serde_json::{Value,json};
use std::path::{Path,PathBuf};

#[derive(Clone,Copy,Debug,PartialEq,Default)]
enum Stage { #[default] Waiting, Introduction, Gift, Follow, Portal, Farewell, Zoo }
#[derive(Default)]
pub(crate) struct State {
    stage:Stage, elapsed:f64, entities:Vec<u64>, events:Vec<Value>, loaded:bool,
    mouse:V, yaw:f64, gait:f64, held:bool, previous:Option<V>, armed:bool,
    pub(crate) lock:bool, caption:Option<String>, gift:bool,
}
fn save_path(host:&Host)->PathBuf {host.output_root().join("Saves/laboratory.json")}
fn read_gift(path:&Path)->Result<bool,String> {
    match std::fs::read(path) {
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(false),
        Err(e)=>Err(format!("laboratory save: {e}")),
        Ok(bytes)=>{let d:Value=serde_json::from_slice(&bytes).map_err(|e|format!("laboratory save: {e}"))?;
            if d["schema_version"]!=1||d["prismal"]!="prismasqueek"||d["custody"]!="town_zoo" {return Err("unsupported laboratory save; retained without overwrite".into());} Ok(true)}
    }
}
fn write_gift(path:&Path)->Result<(),String> {
    let parent=path.parent().ok_or("save directory required")?;std::fs::create_dir_all(parent).map_err(|e|e.to_string())?;
    let temporary=path.with_extension("pending");
    std::fs::write(&temporary,b"{\"schema_version\":1,\"prismal\":\"prismasqueek\",\"owner\":\"player\",\"custody\":\"town_zoo\",\"personal_enclosure\":false}\n").map_err(|e|e.to_string())?;
    std::fs::rename(temporary,path).map_err(|e|e.to_string())
}
/// Same-world endpoint rotation and traversal rearming adapted from Cardinal's
/// ImmersivePortalSystem. No terrain, world IDs or Cardinal registry are imported.
pub(crate) fn map_point(p:V,source:V,destination:V)->V {add(destination,[-(p[0]-source[0]),p[1]-source[1],-(p[2]-source[2])])}
pub(crate) fn map_direction(v:V)->V {[-v[0],v[1],-v[2]]}
fn crossed(previous:V,current:V,center:V,eye:f64)->bool {
    let a=previous[2]-center[2];let b=current[2]-center[2];
    if a*b>0.|| (a-b).abs()<1e-8 {return false;}
    let t=a/(a-b);let p=add(previous,mul(sub(current,previous),t));
    // The complete standing body must fit the circular opening, not just the eye.
    let x=(p[0]-center[0]).abs()+0.32;
    [p[1]-center[1],p[1]-eye+0.35-center[1]].into_iter().all(|y|x*x+y*y<1.7*1.7)
}
fn approach(p:&mut V,target:V,speed:f64,dt:f64)->f64 {
    let d=sub(target,*p);let distance=length(d);let step=(speed*dt).min(distance);
    if distance>1e-8 {*p=add(*p,mul(d,step/distance));}step
}
impl State {
    fn configure(&mut self,host:&mut Host,site:&Site)->Result<(),String> {
        if self.loaded{return Ok(());}
        let gift=read_gift(&save_path(host))?;
        let bytes=std::fs::read(host.mods.content_root("prismals").ok_or("Prismals assets missing")?.join("Procedures/Assets/Laboratory/prismasqueek.json")).map_err(|e|e.to_string())?;
        let mesh:Value=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;
        let vertices=mesh["vertices"].as_array().filter(|v|!v.is_empty()&&v.len()%3==0&&v.len()<=24576).ok_or("invalid Prismasqueek mesh")?;
        let specs=[crate::base_system::layer_four::npc_appearance::spec([0.2,0.85,0.65]),json!({"kind":"visual","shader":"material_surface","vertices":vertices})];
        let parent=host.active_audicle;
        for spec in specs {
            host.active_audicle=parent;let event=host.invoke("AudicleSystem.Create",Value::Null)?;
            self.events.push(event.clone());host.active_audicle=event["audicle"].as_u64();
            let entity=host.invoke("EntitySystem.Create",spec)?["entity"].as_u64().ok_or("laboratory entity missing")?;
            self.entities.push(entity);host.invoke("AudicleSystem.Ready",event.clone())?;host.invoke("AudicleSystem.Go",event)?;
        }
        self.yaw=if gift{0.}else{std::f64::consts::PI};
        self.gift=gift;self.stage=if gift{Stage::Zoo}else{Stage::Waiting};
        self.mouse=if gift{site.zoo_home()}else{site.mouse_start()};self.armed=true;self.loaded=true;Ok(())
    }
    fn close(&mut self,host:&mut Host)->Result<(),String> {
        while let Some(id)=self.entities.last().copied() {host.invoke("EntitySystem.Remove",json!({"entity":id}))?;self.entities.pop();}
        while let Some(event)=self.events.last().cloned() {host.active_audicle=event["audicle"].as_u64();host.invoke("AudicleSystem.Cancel",event)?;self.events.pop();}
        *self=Self::default();Ok(())
    }
    pub(crate) fn dispatch(&mut self,host:&mut Host,hook:&str,input:&Value)->Result<Value,String> {
        let parent=host.active_audicle;let result=self.inner(host,hook,input);host.active_audicle=parent;result
    }
    fn inner(&mut self,host:&mut Host,hook:&str,input:&Value)->Result<Value,String> {
        if hook=="Close" {self.close(host)?;return Ok(Value::Null);}
        if hook=="Snapshot" {return Ok(self.snapshot());}
        if hook!="Step" {return Err("unknown laboratory hook".into());}
        let dt=input["dt"].as_f64().filter(|t|t.is_finite()&&(0. ..=0.25).contains(t)).ok_or("bounded laboratory dt required")?;
        let eye=crate::audio::vector(&input["position"])?;let height=input["eye_height"].as_f64().filter(|h|(0.5..=3.).contains(h)).ok_or("laboratory eye height required")?;
        let Some(site)=host.theatre.venue.as_ref().and_then(|v|v.laboratory.clone()) else{return Ok(self.snapshot());};
        if let Err(e)=self.configure(host,&site){let _=self.close(host);return Err(e);}
        let origin=host.theatre.origin;let p=sub(eye,origin);
        let held=input["talk"]==true;let pressed=held&&!self.held;self.held=held;
        if self.stage==Stage::Waiting && site.contains_lab(p) {
            self.stage=Stage::Introduction;self.elapsed=0.;
        }
        self.lock=matches!(self.stage,Stage::Introduction|Stage::Gift|Stage::Follow|Stage::Portal|Stage::Farewell);
        if self.lock {self.elapsed+=dt;}
        self.caption=match self.stage {
            Stage::Introduction=>Some("Researcher: Welcome to the Prismal laboratory! I have someone for you to meet.".into()),
            Stage::Gift=>Some("Researcher: This is Prismasqueek. He is your Prismal now!".into()),
            Stage::Follow=>Some("Researcher: Until you have an enclosure of your own, I will look after him in the town zoo.".into()),
            Stage::Portal=>Some("Researcher: This red-yarn installation is a portal to the zoo. Come and visit him whenever you like.".into()),
            Stage::Farewell=>Some("Researcher: There he goes! Prismasqueek is safe in the zoo. You can walk through the yarn portal to see him.".into()),
            _=>None,
        };
        let limit=match self.stage {Stage::Introduction=>5.,Stage::Gift=>5.,Stage::Follow=>7.,Stage::Portal=>8.,Stage::Farewell=>6.,_=>f64::INFINITY};
        if self.stage==Stage::Follow {
            let target=add(site.lab,[1.,0.,-3.]);let d=sub(target,self.mouse);
            if length(d)>0.03 {self.yaw=d[0].atan2(d[2]);self.gait+=approach(&mut self.mouse,target,1.2,dt)*7.;}
        }
        if self.stage==Stage::Portal {
            let mut target=site.lab_portal;target[1]=site.lab[1];target[2]+=0.6;
            let d=sub(target,self.mouse);if length(d)>0.03{self.yaw=d[0].atan2(d[2]);self.gait+=approach(&mut self.mouse,target,2.,dt)*7.;}
        }
        if self.elapsed>=limit {
            self.elapsed=0.;self.stage=match self.stage {
                Stage::Introduction=>Stage::Gift,
                Stage::Gift=>{self.gift=true;Stage::Follow},Stage::Follow=>Stage::Portal,
                Stage::Portal=>{write_gift(&save_path(host))?;self.mouse=site.zoo_home();Stage::Farewell},
                Stage::Farewell=>Stage::Zoo,other=>other};
        }
        if self.stage==Stage::Zoo {
            // Friendly bounded following inside the temporary enclosure; the
            // promise of a personal enclosure does not fabricate that feature.
            let inside=(p[0]-site.zoo[0]).abs()<20.&&(p[2]-site.zoo[2]).abs()<20.&&(p[1]-site.zoo[1]).abs()<5.;
            if inside {
                let mut target=p;target[1]=site.zoo[1];let d=sub(target,self.mouse);
                if length(d)>2. {self.yaw=d[0].atan2(d[2]);let target=add(self.mouse,mul(unit(d),length(d)-2.));self.gait+=approach(&mut self.mouse,target,1.7,dt)*7.;}
                self.caption=Some("Prismasqueek follows you. The town zoo is his temporary home until you have an enclosure.".into());
            } else if length(sub(p,site.researcher()))<4.5 {
                self.caption=Some("Researcher: Your Prismasqueek is waiting at the zoo. The yarn portal will take you there.".into());
            }
            if pressed&&inside {self.caption=Some("Prismasqueek: Squeek!".into());}
        }
        let mut destination=None;
        if !self.lock && self.stage==Stage::Zoo {
            if !self.armed && [site.lab_portal,site.zoo_portal].iter().all(|c|length(sub(p,*c))>3.2) {self.armed=true;}
            if self.armed {if let Some(previous)=self.previous {
                for (a,b) in [(site.lab_portal,site.zoo_portal),(site.zoo_portal,site.lab_portal)] {
                    if crossed(previous,p,a,height) {
                        let mut mapped=map_point(p,a,b);let direction=if p[2]>=a[2]{-1.}else{1.};mapped[2]=b[2]+direction*1.5;
                        destination=Some(add(mapped,origin));self.armed=false;break;
                    }
                }
            }}
        }
        self.previous=Some(p);
        let mut out=self.snapshot();out["destination"]=json!(destination);
        if self.lock {
            let focus=if self.stage==Stage::Portal{add(self.mouse,[0.,0.5,0.])}else{site.researcher()};
            out["camera_position"]=json!(add(add(site.lab,[0.,height,-6.]),origin));out["camera_focus"]=json!(add(focus,origin));
        }
        Ok(out)
    }
    fn snapshot(&self)->Value {
        json!({"stage":format!("{:?}",self.stage),"locked":self.lock,"owned":self.gift,"custody":if self.gift{"town_zoo"}else{"laboratory"},"portal_open":self.gift,"caption":self.caption,"researcher":self.entities.first(),"prismasqueek":self.entities.get(1),"mouse":self.mouse,"yaw":self.yaw,"gait":self.gait})
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]fn portal_mapping_round_trips_and_preserves_height(){let a=[10.,2.,30.];let b=[70.,12.,90.];let p=[10.4,2.5,29.];let q=map_point(p,a,b);assert!(length(sub(map_point(q,b,a),p))<1e-12);assert_eq!(map_direction(map_direction([1.,2.,3.])),[1.,2.,3.]);}
    #[test]fn circular_portal_rejects_frame_and_standing_head(){let c=[0.,1.8,0.];assert!(crossed([0.,2.,-1.],[0.,2.,1.],c,2.));assert!(!crossed([1.4,2.,-1.],[1.4,2.,1.],c,2.));assert!(!crossed([0.,4.,-1.],[0.,4.,1.],c,2.));assert!(!crossed([0.,2.,-2.],[0.,2.,-1.],c,2.));}
    #[test]fn ownership_save_is_repeatable_and_invalid_data_is_retained(){let p=std::env::temp_dir().join(format!("wormwood-lab-save-{}/laboratory.json",std::process::id()));let _=std::fs::remove_file(&p);assert!(!read_gift(&p).unwrap());write_gift(&p).unwrap();assert!(read_gift(&p).unwrap());write_gift(&p).unwrap();std::fs::write(&p,b"invalid").unwrap();assert!(read_gift(&p).is_err());assert_eq!(std::fs::read(&p).unwrap(),b"invalid");std::fs::remove_dir_all(p.parent().unwrap()).unwrap();}
}

//! The ordinary title screen is a live view through the production world renderer.
//! No player, physics, project, or network session is started for this observer.
use crate::{host::Host, worlds};
use serde_json::{Value,json};
use std::{path::{Path,PathBuf}, time::Duration};

struct Scene<'a>{host:&'a mut Host, visual:Value, view:Value, prismals:bool, outline:Value}
impl Scene<'_>{
    fn select(&mut self,heading:&str,subtitle:&str,labels:&[String],entry:Option<&str>)->Result<Value,String>{
        let title=json!({"heading":if heading=="MIRROR"{""}else{heading},"subtitle":subtitle,"labels":labels,"entry":entry,"prismals":self.prismals,"scope_paths":self.outline});
        self.host.invoke("GraphicsConnectionSystem.InputMode",json!({"entity":self.visual["entity"],"pointer":true,"pause_menu":{"cheats":false,"flying":false,"noclip":false,"title_menu":title}}))?;
        let mut dimensions=[0.,0.];
        loop{
            let frame=self.host.invoke("AppearanceSystem.Pump",self.visual.clone())?;
            if frame["closed"]==true||frame["keys"][2]==true{return Ok(json!({"title_cancelled":true}));}
            let menu=&frame["flight"]["pause_menu"];
            if menu["title_cancelled"]==true||menu["title_choice"].is_u64(){return Ok(menu.clone());}
            let next=[frame["logical_width"].as_f64().unwrap_or(960.),frame["logical_height"].as_f64().unwrap_or(600.)];
            if next!=dimensions&&next[1]>0.{dimensions=next;self.view["aspect"]=json!(next[0]/next[1]);self.host.invoke("AppearanceSystem.View",self.view.clone())?;}
            std::thread::sleep(Duration::from_millis(16));
        }
    }
}
impl worlds::Menu for Scene<'_>{
    fn pick(&mut self,title:&str,subtitle:&str,labels:&[String])->Result<Option<usize>,String>{
        let packet=self.select(title,subtitle,labels,None)?;
        Ok(packet["title_choice"].as_u64().map(|n|n as usize).filter(|n|*n<labels.len()))
    }
    fn input(&mut self,title:&str,prompt:&str,initial:&str)->Result<Option<String>,String>{
        let packet=self.select(title,prompt,&["Continue".into(),"Back".into()],Some(initial))?;
        Ok((packet["title_choice"]==0).then(||packet["title_text"].as_str().unwrap_or("").to_owned()))
    }
}
fn title_assets(host:&Host)->Result<(Value,Vec<PathBuf>),String>{
    let root=if host.mods.enabled("prismals"){host.mods.content_root("prismals").ok_or("Prismals title assets unavailable")?}else{host.root().to_path_buf()};
    let path=root.join("Procedures/Title/scene.json");
    let bytes=std::fs::read(&path).map_err(|e|format!("Title scene {}: {e}",path.display()))?;
    if bytes.len()>16384{return Err("Title scene is too large".into());}
    let config:Value=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;
    let mut songs=Vec::new();
    for song in config["music"].as_array().ok_or("Title playlist required")?{
        let s=song.as_str().ok_or("Title song path required")?;let p=Path::new(s);
        if p.is_absolute()||p.components().any(|c|!matches!(c,std::path::Component::Normal(_))){return Err("Title music must remain inside its package".into());}
        songs.push(root.join(p));
    }
    Ok((config,songs))
}
pub(crate) fn camera(host:&Host,config:&Value,entity:&Value)->Result<Value,String>{
    let position=crate::audio::vector(&config["position"])?;let target=crate::audio::vector(&config["target"])?;
    let night=match config["space"].as_str(){Some("nightworld")=>true,Some("theatre")=>false,_=>return Err("Unknown title scene coordinate space".into())};
    if night&&!host.mods.enabled("prismals"){return Err("Nightworld title requires the Prismals mod".into());}
    let world=|p:[f64;3]|if night{let c=crate::terrain::nightworld::shaft();crate::terrain::nightworld::world([c[0]+p[0],p[1],c[2]+p[2]])}else{host.theatre.world(p)};
    let eye=world(position);let delta=crate::audio::sub(world(target),eye);
    if delta.iter().any(|v|!v.is_finite())||crate::audio::length(delta)<0.001{return Err("Invalid title camera target".into());}
    let forward=crate::audio::unit(delta);
    let up=if night{[0.,-1.,0.]}else{[0.,1.,0.]};let cross=crate::audio::cross(forward,up);
    if crate::audio::length(cross)<0.001{return Err("Title camera cannot look parallel to vertical".into());}
    let right=crate::audio::unit(cross);let up=crate::audio::unit(crate::audio::cross(right,forward));
    // Security cameras preserve an already-sampled view in AppearanceSystem.
    // Supply the same calendar/air sample as every normal game camera before
    // fixing the authored title time. A day fraction alone is not a complete
    // environment: clouds and seasonal materials also require the calendar.
    let mut view=crate::base_system::layer_four::atmosphere::Lighting::enrich(&json!({"entity":entity["entity"],"position":eye,"forward":forward,"right":right,"up":up,"yaw":0.,"pitch":0.,"aspect":1.6,"security_camera":true,"time":0.}));
    let fraction=config["day_fraction"].as_f64().filter(|v|v.is_finite()).unwrap_or(0.5).rem_euclid(1.);
    view["day_night"]=json!({"fraction":fraction,"clock":"America/New_York","speed":0});
    Ok(view)
}
pub(crate) fn run(host:&mut Host,_input:&Value)->Result<Value,String>{
    let root=host.root().to_path_buf();let instance=crate::instances::active_root()?;
    let backend=host.backend().to_owned();let prismals=host.mods.enabled("prismals");
    let (config,songs)=title_assets(host)?;
    host.invoke("TheatreSystem.Configure",Value::Null)?;
    let cue=host.invoke("AudicleSystem.Create",Value::Null)?;
    let mut visual=None;
    let result=(||{
        let definition=host.invoke("CueProcedureSystem.Load",json!({"procedure":"planet_surface"}))?;
        let entity=host.invoke("EntitySystem.Create",definition["visual"].clone())?;visual=Some(entity.clone());
        host.invoke("AppearanceSystem.Prepare",entity.clone())?;
        host.invoke("AudicleSystem.Ready",cue.clone())?;host.invoke("AudicleSystem.Go",cue.clone())?;
        let view=camera(host,&config,&entity)?;
        host.invoke("AppearanceSystem.View",view.clone())?;
        if let Err(e)=crate::native_services::title_music(&songs){
            eprintln!("Title music failed: {e}");
        }
        let mut scene=Scene{host,visual:entity,view,prismals,outline:config["scope_paths"].clone()};
        worlds::choose(&root,&instance,&backend,&mut scene).map(|world|json!({"world":world}))
    })();
    let _=crate::native_services::title_music(&[]);
    let mut errors=Vec::new();
    if let Some(visual)=visual{
        if let Err(e)=host.invoke("GraphicsConnectionSystem.InputMode",json!({"entity":visual["entity"],"pointer":true})){errors.push(e);}
        if let Err(e)=host.invoke("AppearanceSystem.Release",visual.clone()){errors.push(e);}
        if let Err(e)=host.invoke("EntitySystem.Remove",visual){errors.push(e);}
    }
    if let Err(e)=host.invoke(if result.is_ok(){"AudicleSystem.Finish"}else{"AudicleSystem.Cancel"},cue){errors.push(e);}
    match result {Ok(value) if errors.is_empty()=>Ok(value),other=>Err(format!("Title screen: {}; cleanup: {}",other.err().unwrap_or_default(),errors.join("; ")))}
}

#[cfg(test)]mod tests{
 use super::*;
 #[test]fn title_assets_are_local_and_prismals_has_its_own_soundtrack(){
  let root=Path::new(env!("CARGO_MANIFEST_DIR"));
  let base:Value=serde_json::from_slice(&std::fs::read(root.join("Procedures/Title/scene.json")).unwrap()).unwrap();
  let mod_root=root.join("../Prismals/Assets");
  let prismals:Value=serde_json::from_slice(&std::fs::read(mod_root.join("Procedures/Title/scene.json")).unwrap()).unwrap();
  assert_eq!(base["space"],"theatre");assert_eq!(prismals["space"],"nightworld");assert!(base["scope_paths"].is_null());assert_eq!(prismals["scope_paths"].as_array().unwrap().len(),8);
  assert_eq!(base["music"].as_array().unwrap().len(),2);assert_ne!(base["music"],prismals["music"]);
  for (data,dir) in [(base,root.to_path_buf()),(prismals,mod_root)]{for p in data["music"].as_array().unwrap(){let p=p.as_str().unwrap();assert!(!p.contains("://")&&!p.contains("room_eyes"));assert!(dir.join(p).is_file(),"{p}");}}
 }
}

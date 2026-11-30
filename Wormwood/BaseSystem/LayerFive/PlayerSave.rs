//! Store exploration position in the selected world, independently of its DAW.
use serde::{Deserialize, Serialize};
use std::{fs, io::{ErrorKind,Write}, path::Path};
#[derive(Deserialize,Serialize)]
pub(super) struct Pose {
    pub(super) position:[f64;3],
    pub(super) forward:[f64;3],
    #[serde(default)]
    pub(super) at_computer: bool,
}
impl Pose {
    pub(super) fn read(dir:&Path)->Result<Option<Self>,String>{
        let file=match fs::File::open(dir.join("player.json")){
            Err(e) if e.kind()==ErrorKind::NotFound=>return Ok(None),
            r=>r.map_err(|e|format!("Read player position: {e}"))?
        };
        if file.metadata().map_err(|e|e.to_string())?.len()>4096{return Err("Player save is too large".into());}
        let pose:Self=serde_json::from_reader(file).map_err(|e|format!("Invalid player save: {e}"))?;
        let radius=super::dot(pose.position,pose.position).sqrt();
        if !(super::RADIUS/2. ..=super::RADIUS*10.).contains(&radius)
            || !(0.9..=1.1).contains(&super::dot(pose.forward,pose.forward)){
            return Err("Invalid saved player coordinates".into());
        }
        Ok(Some(pose))
    }
    pub(super) fn write(&self,dir:&Path)->Result<(),String>{
        let tmp=dir.join(format!(".player-{}.tmp",std::process::id()));
        let mut f=fs::File::create(&tmp).map_err(|e|e.to_string())?;
        serde_json::to_writer(&mut f,self).map_err(|e|e.to_string())?;
        f.flush().and_then(|_|f.sync_all()).and_then(|_|fs::rename(tmp,dir.join("player.json"))).map_err(|e|format!("Save player position: {e}"))
    }
}

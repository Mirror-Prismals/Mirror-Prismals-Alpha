//! External sidechains use post-insert, pre-fader track audio and explicit graph dependencies.
use serde_json::Value;
use super::document::State;
#[derive(Clone,Debug)]
pub(crate) struct Route {pub insert:u64,pub source:String,pub target:String,pub before:usize}
pub(crate) fn routes(status:&Value)->Vec<Route>{
    let mut result=Vec::new();let mut latencies=std::collections::BTreeMap::<String,usize>::new();
    for row in status["inserts"].as_array().into_iter().flatten(){
        if row["chain"].as_str().unwrap_or("playback")!="playback"{continue;}
        let target=row["track"].as_str().unwrap_or("").to_owned();let before=*latencies.get(&target).unwrap_or(&0);
        if row["plugin_id"]=="Sidechain"{if let Some(insert)=row["id"].as_u64(){result.push(Route{insert,source:row["state"]["source"].as_str().unwrap_or("").into(),target:target.clone(),before});}}
        latencies.insert(target,before.saturating_add(row["latency_frames"].as_u64().unwrap_or(0)as usize));
    }result
}
pub(crate) fn edges(ids:&[&str],routes:&[Route])->Vec<(usize,usize)>{
    routes.iter().filter_map(|r|Some((ids.iter().position(|id|*id==r.source)?,ids.iter().position(|id|*id==r.target)?))).collect()
}
pub(crate) fn activate(active:&mut[bool],downstream:&[Option<usize>],dependencies:&[(usize,usize)]){
    for &(src,dst) in dependencies{active[src]=true;active[dst]=true;}
    for _ in 0..active.len(){for (src,next) in downstream.iter().enumerate(){if next.is_some_and(|dst|active[dst]){active[src]=true;}}}
}
pub(crate) fn validate(s:&State,status:&Value,override_output:Option<(&str,&str)>)->Result<(),String>{
    let ids:Vec<_>=s.track_order.iter().map(String::as_str).chain(s.buses.rows.iter().filter(|b|b.kind=="channel").map(|b|b.id.as_str())).collect();
    let downstream:Vec<_>=ids.iter().map(|id|{
        let out=override_output.filter(|(owner,_)|owner==id).map(|(_,out)|out).unwrap_or_else(||s.tracks.get(*id).map(|t|t.output.as_str()).unwrap_or_else(||s.buses.rows.iter().find(|b|b.id==*id).map_or("",|b|b.output.as_str())));
        ids.iter().position(|next|*next==out)
    }).collect();
    super::delay_compensation::Plan::with_dependencies(&downstream,&vec![0;ids.len()],0,&edges(&ids,&routes(status))).map(|_|()).map_err(|_|"Sidechain routing would create feedback".into())
}
pub(crate) fn sources(status:&Value,track:&str)->Vec<String>{
    let routes=routes(status);let mut result=vec![track.to_owned()];let mut at=0;
    while at<result.len(){let target=result[at].clone();for r in routes.iter().filter(|r|r.target==target&&!r.source.is_empty()){if !result.contains(&r.source){result.push(r.source.clone());}}at+=1;}
    result.remove(0);result
}

pub(crate) fn validate_source(s:&State,id:&str)->Result<(),String>{
    if id.is_empty()||s.tracks.get(id).is_some_and(|t|matches!(t.kind.as_str(),"audio"|"midi"))||s.buses.rows.iter().any(|b|b.id==id&&b.kind=="channel"){Ok(())}
    else{Err("Choose an audio/MIDI track or channel as sidechain source".into())}
}

// Ancestors needed to freeze one target, including audio feeding its trigger.
pub(crate) fn required_sources(s:&State,track:&str)->Vec<String>{
    let routes=routes(&s.plugins.status());let mut result=vec![track.to_owned()];let mut at=0;
    while at<result.len(){
        let target=result[at].clone();
        let upstream=s.tracks.values().filter(|t|t.output==target).map(|t|t.id.clone())
            .chain(s.buses.rows.iter().filter(|b|b.kind=="channel"&&b.output==target).map(|b|b.id.clone()))
            .chain(routes.iter().filter(|r|r.target==target&&!r.source.is_empty()).map(|r|r.source.clone()));
        for id in upstream{if !result.contains(&id){result.push(id);}}at+=1;
    }
    result.remove(0);result
}

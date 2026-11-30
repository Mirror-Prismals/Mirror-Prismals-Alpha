//! Sidechain face controls. Native menus keep track names and numeric values readable.
use serde_json::{json,Value};
use std::collections::BTreeMap;
pub(crate) fn controls(r:[f64;4],s:f64)->Vec<(&'static str,[f64;4])>{
    let mut out=vec![("source",[r[0]+10.*s,r[1]+25.*s,r[2]-20.*s,17.*s])];
    for (i,key) in ["mode","ratio","threshold_db","amount_db","attack_ms","release_ms","frequency_hz","q"].into_iter().enumerate(){
        out.push((key,[r[0]+10.*s+(i%2)as f64*(r[2]-16.*s)*0.5,r[1]+44.*s+(i/2)as f64*19.*s,(r[2]-24.*s)*0.5,17.*s]));
    }out
}
pub(crate) fn choices(key:&str,insert:&Value,tracks:&[Value])->Vec<(String,Value)>{
    if (key=="ratio"&&insert["state"]["mode"]=="ducker") || (matches!(key,"frequency_hz"|"q")&&insert["state"]["mode"]!="eq"){return Vec::new();}
    match key{
        "source"=>std::iter::once(("No trigger".into(),json!(""))).chain(tracks.iter().filter(|t|t["id"]!=insert["track"]&&matches!(t["kind"].as_str(),Some("audio"|"midi"|"channel"))).map(|t|(t["name"].as_str().or(t["id"].as_str()).unwrap_or("Track").to_owned(),t["id"].clone()))).collect(),
        "mode"=>vec![("Compressor".into(),json!("compressor")),("Dynamic EQ".into(),json!("eq")),("Volume ducker".into(),json!("ducker"))],
        _=>{
            let values:&[f64]=match key{
                "ratio"=>&[1.,2.,3.,4.,6.,8.,12.,20.],
                "threshold_db"=>&[-60.,-48.,-36.,-30.,-24.,-18.,-12.,-6.,0.],
                "amount_db"=>&[0.,3.,6.,9.,12.,18.,24.,36.,60.],
                "attack_ms"=>&[0.1,1.,3.,5.,10.,20.,50.,100.,250.,500.],
                "release_ms"=>&[5.,20.,50.,100.,180.,250.,500.,1000.,2000.,3000.],
                "frequency_hz"=>&[20.,40.,60.,80.,100.,150.,200.,300.,500.,1000.,2000.,4000.,8000.,12000.,16000.,20000.],
                "q"=>&[0.3,0.5,0.7,1.,1.4,2.,4.,8.,10.],_=>&[]
            };
            values.iter().map(|v|(format!("{v}"),json!(v))).collect()
        }
    }
}
pub(crate) fn presentation(insert:&Value,r:[f64;4],scale:f64,names:&BTreeMap<String,String>)->Value{
    let state=&insert["state"];let source=state["source"].as_str().unwrap_or("");
    let number=|key:&str,default:f64|state[key].as_f64().unwrap_or(default);
    let labels=controls(r,scale).into_iter().filter(|(key,_)| !((*key=="ratio"&&state["mode"]=="ducker")||(matches!(*key,"frequency_hz"|"q")&&state["mode"]!="eq"))).map(|(key,rect)|{
        let label=match key{
            "source"=>if source.is_empty(){"SELECT TRIGGER TRACK".into()}else{format!("FROM: {}",names.get(source).map(String::as_str).unwrap_or("Missing track"))},
            "mode"=>match state["mode"].as_str(){Some("eq")=>"DYNAMIC EQ",Some("ducker")=>"DUCKER",_=>"COMPRESSOR"}.into(),
            "ratio"=>format!("RATIO {:.1}:1",number(key,4.)),
            "threshold_db"=>format!("THRESH {:.0} dB",number(key,-24.)),
            "amount_db"=>format!("DEPTH {:.0} dB",number(key,6.)),
            "attack_ms"=>format!("ATT {:.1} ms",number(key,10.)),
            "release_ms"=>format!("REL {:.0} ms",number(key,180.)),
            "frequency_hz"=>format!("BAND {:.0} Hz",number(key,1000.)),
            _=>format!("Q {:.1}",number(key,1.))
        };json!({"rect":rect,"label":label})
    }).collect::<Vec<_>>();
    let controls=super::stock_eq::Controls::new(r,scale);
    json!({"sidechain":true,"gem_surface":true,"rect":r,"plot":controls.plot,"controls":labels,
        "bypass":controls.bypass,"remove":controls.remove,"bypassed":insert["bypassed"],"scale":scale,
        "title":format!("SIDECHAIN   -{:.1} dB",insert["reduction_db"].as_f64().unwrap_or(0.)),
        "hint":"Click a setting to choose its value"})
}

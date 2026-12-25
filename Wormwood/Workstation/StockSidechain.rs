//! Sidechain face controls. Relative drags edit values without opening menus.
use serde_json::{json,Value};
use std::collections::BTreeMap;
pub(crate) fn controls(r:[f64;4],s:f64)->Vec<(&'static str,[f64;4])>{
    let mut out=vec![("source",[r[0]+10.*s,r[1]+25.*s,r[2]-20.*s,17.*s])];
    for (i,key) in ["mode","ratio","threshold_db","amount_db","attack_ms","release_ms","frequency_hz","q"].into_iter().enumerate(){
        out.push((key,[r[0]+10.*s+(i%2)as f64*(r[2]-16.*s)*0.5,r[1]+44.*s+(i/2)as f64*19.*s,(r[2]-24.*s)*0.5,17.*s]));
    }out
}
/// A captured relative drag. Discrete choices clamp at the ends; continuous
/// parameters retain their actual saved value at the press origin.
pub(crate) struct ValueDrag {
    pub id:u64,
    pub key:&'static str,
    start:[f64;2],
    scale:f64,
    axis:Option<usize>,
    values:DragValues,
}
enum DragValues {
    Choices(Vec<Value>,usize,Value),
    Number { start:f64,min:f64,max:f64,log:bool,quantum:f64 },
}
impl ValueDrag {
    pub(crate) fn choices(id:u64,key:&'static str,start:[f64;2],scale:f64,current:Value,values:Vec<Value>)->Option<Self>{
        if values.is_empty(){return None;}
        let index=values.iter().position(|v|v==&current ||
            v.as_f64().zip(current.as_f64()).is_some_and(|(a,b)|a==b)).unwrap_or(0);
        Some(Self{id,key,start,scale,axis:None,values:DragValues::Choices(values,index,current)})
    }
    fn number(id:u64,key:&'static str,start:[f64;2],scale:f64,current:f64,min:f64,max:f64,log:bool,quantum:f64)->Self{
        Self{id,key,start,scale,axis:None,values:DragValues::Number{start:current.clamp(min,max),min,max,log,quantum}}
    }
    pub(crate) fn value(&mut self,point:[f64;2])->Option<Value>{
        let delta=[(point[0]-self.start[0])/self.scale.max(0.001),(self.start[1]-point[1])/self.scale.max(0.001)];
        if self.axis.is_none(){
            if delta[0].abs().max(delta[1].abs())<3. {return None;}
            self.axis=Some(if delta[0].abs()>=delta[1].abs(){0}else{1});
        }
        let d=delta[self.axis.unwrap()];
        Some(match &self.values{
            DragValues::Choices(values,index,original)=>{
                let step=(d/14.).round() as isize;
                if step==0{original.clone()}else{
                    values[(*index as isize+step).clamp(0,values.len() as isize-1) as usize].clone()
                }
            },
            DragValues::Number{start,min,max,log,quantum}=>{
                if d.abs()<3.{return Some(json!(start));}
                let v=if *log{start*(max/min).powf(d/180.)}else{start+(max-min)*d/180.};
                json!(((v/quantum).round()*quantum).clamp(*min,*max))
            }
        })
    }
}
fn visible(key:&str,state:&Value)->bool{
    !(key=="ratio"&&state["mode"]=="ducker" || matches!(key,"frequency_hz"|"q")&&state["mode"]!="eq")
}
pub(crate) fn drag(key:&'static str,insert:&Value,tracks:&[&Value],point:[f64;2],scale:f64)->Option<ValueDrag>{
    let state=&insert["state"];let id=insert["id"].as_u64()?;
    if !visible(key,state){return None;}
    let current=state[key].clone();
    let discrete=match key{
        "source"=>Some(std::iter::once(json!("")).chain(tracks.iter().filter(|t|t["id"]!=insert["track"]&&matches!(t["kind"].as_str(),Some("audio"|"midi"|"channel"))).map(|t|t["id"].clone())).collect()),
        "mode"=>Some(vec![json!("ducker"),json!("compressor"),json!("eq")]),
        _=>None
    };
    if let Some(values)=discrete{return ValueDrag::choices(id,key,point,scale,current,values);}
    let (default,min,max,log,quantum)=match key{
        "threshold_db"=>(-24.,-60.,0.,false,1.),
        "amount_db"=>(6.,0.,60.,false,1.),
        "ratio"=>(4.,1.,20.,false,0.1),
        "attack_ms"=>(10.,0.1,500.,true,0.1),
        "release_ms"=>(180.,5.,3000.,true,1.),
        "frequency_hz"=>(1000.,20.,20000.,true,1.),
        "q"=>(1.,0.3,10.,true,0.1),
        _=>return None
    };
    Some(ValueDrag::number(id,key,point,scale,current.as_f64().unwrap_or(default),min,max,log,quantum))
}
pub(crate) fn presentation(insert:&Value,r:[f64;4],scale:f64,names:&BTreeMap<String,String>)->Value{
    let state=&insert["state"];let source=state["source"].as_str().unwrap_or("");
    let number=|key:&str,default:f64|state[key].as_f64().unwrap_or(default);
    let labels=controls(r,scale).into_iter().filter(|(key,_)| visible(key,state)).map(|(key,rect)|{
        let label=match key{
            "source"=>if source.is_empty(){"DRAG TO SELECT TRIGGER".into()}else{format!("FROM: {}",names.get(source).map(String::as_str).unwrap_or("Missing track"))},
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
        "hint":"Drag settings up/down or left/right"})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn insert()->Value {
        json!({"id":7,"track":"self","state":{"source":"","mode":"ducker",
            "threshold_db":-24.0,"attack_ms":10.0}})
    }

    #[test]
    fn trigger_drag_steps_both_ways_and_only_uses_eligible_tracks(){
        let rows=[
            json!({"id":"self","kind":"audio"}),
            json!({"id":"a","kind":"audio"}),
            json!({"id":"cc","kind":"cc"}),
            json!({"id":"m","kind":"midi"}),
            json!({"id":"mix","kind":"mix"}),
            json!({"id":"c","kind":"channel"})
        ];
        let tracks=rows.iter().collect::<Vec<_>>();
        let mut d=drag("source",&insert(),&tracks,[100.,100.],1.).unwrap();
        assert_eq!(d.value([100.,100.]),None);
        assert_eq!(d.value([100.,86.]),Some(json!("a")));
        assert_eq!(d.value([100.,72.]),Some(json!("m")));
        assert_eq!(d.value([100.,0.]),Some(json!("c")));
        assert_eq!(d.value([100.,86.]),Some(json!("a")));
        assert_eq!(d.value([100.,100.]),Some(json!("")));
        assert_eq!(d.value([100.,150.]),Some(json!("")));
    }

    #[test]
    fn sidechain_values_are_relative_clamped_and_mode_specific(){
        let p=insert();
        let mut d=drag("threshold_db",&p,&[],[100.,100.],2.).unwrap();
        assert_eq!(d.value([100.,100.]),None);
        assert_eq!(d.value([136.,100.]),Some(json!(-18.0)));
        assert_eq!(d.value([64.,100.]),Some(json!(-30.0)));
        assert_eq!(d.value([1000.,100.]),Some(json!(0.0)));
        assert_eq!(d.value([-1000.,100.]),Some(json!(-60.0)));
        assert_eq!(d.value([100.,100.]),Some(json!(-24.0)));
        assert!(drag("ratio",&p,&[],[0.,0.],1.).is_none());
        assert!(drag("frequency_hz",&p,&[],[0.,0.],1.).is_none());
        let mut mode=drag("mode",&p,&[],[100.,100.],1.).unwrap();
        assert_eq!(mode.value([100.,86.]),Some(json!("compressor")));
        assert_eq!(mode.value([100.,72.]),Some(json!("eq")));
        assert_eq!(mode.value([100.,100.]),Some(json!("ducker")));
        let mut attack=drag("attack_ms",&p,&[],[0.,0.],1.).unwrap();
        assert!(attack.value([0.,-30.]).unwrap().as_f64().unwrap()>10.);
        assert!(attack.value([0.,30.]).unwrap().as_f64().unwrap()<10.);
    }

    #[test]
    fn eq_slope_drag_uses_the_seven_supported_values_without_wrapping(){
        let mut d=super::super::stock_eq::slope_drag(7,1,24.,[100.,100.],1.).unwrap();
        assert_eq!(d.key,"high_slope");
        assert_eq!(d.value([100.,100.]),None);
        assert_eq!(d.value([114.,100.]),Some(json!(30)));
        assert_eq!(d.value([86.,100.]),Some(json!(18)));
        assert_eq!(d.value([0.,100.]),Some(json!(6)));
        assert_eq!(d.value([500.,100.]),Some(json!(48)));
        assert_eq!(d.value([100.,100.]).unwrap().as_f64(),Some(24.));
    }
}

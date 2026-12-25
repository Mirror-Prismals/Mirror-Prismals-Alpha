//! A timeline ruler, never a transport clock or an audio processor.
//! The wall-clock sample span is authoritative; BPM is only its musical label.
use serde_json::{Value,json};

pub(crate) fn signature(value:Option<&Value>)->Result<(u64,u64),String>{
    let Some(v)=value else{return Ok((4,4));};
    let n=v["numerator"].as_u64().filter(|n|(1..=32).contains(n)).ok_or("Time signature needs 1–32 beats per bar")?;
    let d=v["denominator"].as_u64().filter(|d|[1,2,4,8,16,32].contains(d)).ok_or("Time signature denominator must be 1, 2, 4, 8, 16 or 32")?;
    Ok((n,d))
}

/// Long spans gain powers-of-two quarter-note pulses. Short spans retain their
/// naturally high BPM. Full precision remains separate from display rounding.
pub(crate) fn tempo(frames:u64,rate:u32)->(f64,u64){
    let mut pulses=1u64;
    let base=60.*f64::from(rate)/frames.max(1) as f64;
    while base*(pulses as f64)<70. && pulses<(1<<32){pulses*=2;}
    (base*pulses as f64,pulses)
}

// Match the visible ruler exactly, including fractional sample rounding.
fn beat_frame(frames:u64,pulses:u64,denominator:u64,beat:u64)->u64 {
    let den=u128::from(pulses)*u128::from(denominator);
    let num=u128::from(frames)*u128::from(beat)*4;
    ((num+den/2)/den) as u64
}

/// Snap within a screen-space radius, independent of the transport tempo.
/// A moving clip never attracts its own edges or ruler ticks.
pub(crate) fn snap(clips:&[Value],time:f64,seconds_per_point:f64,exclude:Option<&str>)->f64 {
    let mut nearest=time;
    let mut distance=seconds_per_point*7.;
    for clip in clips {
        if exclude.is_some_and(|id|clip["id"]==id) {continue;}
        let Some(start)=clip["start_seconds"].as_f64() else {continue};
        let mut consider=|candidate:f64| {
            let delta=(candidate-time).abs();
            if delta<=distance {nearest=candidate;distance=delta;}
        };
        consider(start);
        if clip["kind"]!="meter" {continue;}
        let Some(span)=clip["duration_seconds"].as_f64().filter(|v|*v>0.) else {continue};
        if time<start-7.*seconds_per_point || time>start+span+7.*seconds_per_point {continue;}
        let rate=clip["sample_rate"].as_u64().unwrap_or(48000).clamp(8000,192000) as u32;
        let frames=(span*f64::from(rate)).round().max(1.) as u64;
        let (_,pulses)=tempo(frames,rate);
        let (_,d)=signature(clip.get("meter")).unwrap_or((4,4));
        let slots=pulses as f64*d as f64/4.;
        let at=((time-start)*f64::from(rate)/frames as f64*slots).clamp(0.,slots);
        for beat in [at.floor() as u64,at.ceil() as u64] {
            let frame=beat_frame(frames,pulses,d,beat);
            if frame<=frames {consider(start+frame as f64/f64::from(rate));}
        }
    }
    nearest
}

pub(crate) fn overlay(c:&Value,_start:f64,duration:f64,rect:[f64;4],origin:f64,pixels_per_second:f64)->Value{
    let rate=c["sample_rate"].as_u64().unwrap_or(48000).clamp(8000,192000)as u32;
    let frames=(duration*f64::from(rate)).round().max(1.) as u64;
    let (bpm,pulses)=tempo(frames,rate);
    let (n,d)=signature(c.get("meter")).unwrap_or((4,4));
    let slots=pulses as f64*d as f64/4.;
    let spacing=duration*pixels_per_second/slots.max(1.);
    let stride=(10./spacing.max(0.000001)).ceil().max(1.)as u64;
    let first=(((rect[0]-origin)/(duration*pixels_per_second).max(0.000001)*slots).floor().max(0.)as u64/stride)*stride;
    let mut ticks=Vec::new();
    for beat in (first..=(slots.ceil()as u64)).step_by(stride as usize).take(511){
        // Round each rational position independently, never add rounded periods.
        let offset=beat_frame(frames,pulses,d,beat);
        if offset>frames{break;}
        let x=origin+offset as f64/f64::from(rate)*pixels_per_second;
        if x<rect[0]-1.||x>rect[0]+rect[2]+1.{continue;}
        let bar=beat%n==0;
        ticks.push(json!({"x":x,"bar":bar,"label":if bar{format!("{}",beat/n+1)}else{String::new()}}));
    }
    let tint=super::cardinal_theme::indicator_color(2).unwrap_or([0.9,0.06,0.06,1.]);
    json!({"kind":"meter","color":[tint[0],tint[1],tint[2]],"clip":rect,"reading":format!("{bpm:.3} BPM · {n}/{d}"),"ticks":ticks})
}

pub(crate) fn open_menu(host:&mut crate::host::Host,id:&str)->Result<(),String>{
    let snapshot=host.invoke("WorkstationDataSystem.Snapshot",Value::Null)?;
    let mut clip=snapshot["clips"].as_array().and_then(|clips|clips.iter().find(|c|c["id"]==id&&c["kind"]=="meter")).cloned().ok_or("Meter ruler disappeared")?;
    let (mut n,mut d)=signature(clip.get("meter"))?;
    let common=[(2,4),(3,4),(4,4),(5,4),(6,8),(7,8),(9,8),(12,8)];
    let mut items:Vec<Value>=common.iter().enumerate().map(|(i,(a,b))|json!({"label":format!("{a}/{b}"),"value":i,"checked":n==*a&&d==*b})).collect();
    items.push(json!({"label":"Beats per bar…","value":8}));items.push(json!({"label":"Beat unit…","value":9}));
    let selected=host.invoke("PluginConnectionSystem.Menu",json!({"items":items}))?["selection"].as_u64();
    match selected {
        Some(i @ 0..=7)=>(n,d)=common[i as usize],
        Some(8)=>{let items:Vec<Value>=(1..=32).map(|v|json!({"label":format!("{v}"),"value":v,"checked":n==v})).collect();let s=host.invoke("PluginConnectionSystem.Menu",json!({"items":items}))?;let Some(v)=s["selection"].as_u64().filter(|v|(1..=32).contains(v))else{return Ok(());};n=v;},
        Some(9)=>{let items:Vec<Value>=[1,2,4,8,16,32].iter().map(|v|json!({"label":format!("1/{v}"),"value":v,"checked":d==*v})).collect();let s=host.invoke("PluginConnectionSystem.Menu",json!({"items":items}))?;let Some(v)=s["selection"].as_u64().filter(|v|[1,2,4,8,16,32].contains(v))else{return Ok(());};d=v;},
        _=>return Ok(()),
    }
    clip["meter"]=json!({"numerator":n,"denominator":d});clip["document_revision"]=snapshot["revision"].clone();
    host.invoke("WorkstationDataSystem.PutClip",clip)?;Ok(())
}

#[cfg(test)] mod tests{
    use super::*;
    #[test]fn meter_track_tempo_octaves_preserve_exact_loop_and_short_fast_pulses(){
        assert_eq!(tempo(24000,48000),(120.,1));assert_eq!(tempo(12000,48000),(240.,1));
        assert_eq!(tempo(384000,48000),(120.,16));assert_eq!(tempo(768000,48000),(120.,32));
        let (bpm,p)=tempo(381237,48000);assert!((bpm*381237./(60.*48000.)-p as f64).abs()<1e-12);
    }
    #[test]fn snapping_uses_meter_ticks_and_other_clip_starts_only(){
        let clips=[json!({"id":"r","kind":"meter","start_seconds":2.,"duration_seconds":8.,"sample_rate":48000}),
            json!({"id":"m","kind":"midi","start_seconds":1.25,"duration_seconds":1.})];
        assert_eq!(snap(&clips,2.54,0.01,None),2.5);
        assert_eq!(snap(&clips,2.61,0.01,None),2.61);
        assert_eq!(snap(&clips,1.29,0.01,None),1.25);
        assert_eq!(snap(&clips,1.29,0.01,Some("m")),1.29);
        assert_eq!(snap(&clips,10.49,0.01,None),10.49);
    }
    #[test]fn meter_track_tick_positions_are_independently_sample_rounded(){
        let c=json!({"sample_rate":48000,"meter":{"numerator":7,"denominator":8}});
        let span=381237.;let v=overlay(&c,0.,span/48000.,[0.,0.,1000.,60.],0.,1000.*48000./span);
        assert!(v["reading"].as_str().unwrap().contains("7/8"));
        for tick in v["ticks"].as_array().unwrap(){let sample=tick["x"].as_f64().unwrap()/1000.*span;assert!((sample-sample.round()).abs()<1e-8);}
        assert!(v["ticks"].as_array().unwrap().len()<=512);
    }
}

#[cfg(test)] mod document_tests{
    use super::*;
    use super::super::document::{State,dispatch};
    fn edit(s:&mut State,hook:&str,mut v:Value)->Result<Value,String>{v["document_revision"]=json!(s.revision);dispatch(s,hook,&v)}
    #[test]fn meter_track_resize_undo_signature_and_varispeed_are_independent(){
        let mut s=State::default();
        edit(&mut s,"PutTrack",json!({"id":"meter","name":"Meter","kind":"meter"})).unwrap();
        edit(&mut s,"PutClip",json!({"id":"r","track":"meter","kind":"meter","start_seconds":1.000003,"duration_seconds":8.000001})).unwrap();
        let initial=s.clips["r"].snapshot();assert_eq!(initial["bpm"],120.);assert_eq!(initial["span_frames"],384000);
        assert_eq!(initial["start_seconds"],1.);
        edit(&mut s,"TrimClip",json!({"id":"r","start_fraction":0.,"end_fraction":2.})).unwrap();
        assert_eq!(s.clips["r"].snapshot()["span_frames"],768000);assert_eq!(s.clips["r"].snapshot()["bpm"],120.);
        edit(&mut s,"Undo",json!({})).unwrap();assert_eq!(s.clips["r"].snapshot(),initial);
        edit(&mut s,"TrimClip",json!({"id":"r","start_fraction":-0.125,"end_fraction":1.})).unwrap();
        assert_eq!(s.clips["r"].snapshot()["start_seconds"],0.);
        assert_eq!(s.clips["r"].snapshot()["span_frames"],432000);
        edit(&mut s,"Undo",json!({})).unwrap();
        let mut patch=initial.clone();patch["meter"]=json!({"numerator":7,"denominator":8});edit(&mut s,"PutClip",patch).unwrap();
        let ruler=s.clips["r"].snapshot();assert_eq!(ruler["bpm"],120.);assert_eq!(ruler["meter"]["numerator"],7);
        assert!(edit(&mut s,"PutTrack",json!({"id":"speed","name":"Speed","kind":"varispeed"})).is_err());
        assert_eq!(s.clips["r"].snapshot(),ruler);
        edit(&mut s,"SetMusicalTime",json!({"bpm":93.})).unwrap();assert_eq!(s.clips["r"].snapshot(),ruler);
        let before=dispatch(&mut s,"Snapshot",&Value::Null).unwrap();let revision=s.revision;
        assert!(edit(&mut s,"PutClip",json!({"id":"bad","track":"meter","kind":"meter","start_seconds":0.,"duration_seconds":0.})).is_err());
        assert_eq!(s.revision,revision);assert_eq!(dispatch(&mut s,"Snapshot",&Value::Null).unwrap(),before);
        let revision=s.revision;
        let rendered=dispatch(&mut s,"RenderRange",&json!({"document_revision":revision,"sample_rate":48000,"start_frame":0,"frames":128})).unwrap();
        assert!(rendered["track_mix"].as_array().unwrap().iter().all(|t|t["id"]!="meter"));
    }
}

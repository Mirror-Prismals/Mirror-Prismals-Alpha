//! Fullscreen-only catalog artwork. One audio worker and bounded cached native
//! editor snapshots; preview instances never enter a song's processing graph.
use super::plugin_browser::{Item,Layout};
use serde_json::{Value,json};
use std::{collections::BTreeMap,sync::mpsc,time::{Duration,Instant}};

#[derive(Default)]
pub(crate) struct Cache {
    values:BTreeMap<String,Value>,
    worker:Option<mpsc::Receiver<(String,Value)>>,
    last_plugin:Option<Instant>,
    native_deferred:bool,
    native_pending:bool,
}
fn key(item:&Item)->Option<String>{match item {
    Item::Audio(v)=>Some(format!("audio:{}:{}:{}",v["path"].as_str()?,v["bytes"],v["modified"])),
    Item::Plugin(v) if v["format"]!="Stock"=>Some(format!("plugin:{}:{}",v["format"],v["plugin_id"])),
    _=>None,
}}
fn visible(layout:&Layout,r:[f64;4])->bool {
    r[1]+r[3]>layout.content[1]&&r[1]<layout.content[1]+layout.content[3]
}
impl Cache {
    pub(crate) fn cancel_native(&mut self)->bool {std::mem::take(&mut self.native_pending)}
    pub(crate) fn update(&mut self,layout:&Layout,allow_native:bool,mut native:impl FnMut(Value)->Result<Value,String>)->bool {
        self.native_deferred=!allow_native;
        let mut changed=false;
        if let Some(worker)=&self.worker { match worker.try_recv(){
            Ok((key,value))=>{self.values.insert(key,value);self.worker=None;changed=true;},
            Err(mpsc::TryRecvError::Disconnected)=>{self.worker=None;},
            Err(mpsc::TryRecvError::Empty)=>{},
        }}
        if !layout.previews || !allow_native {
            if self.cancel_native(){let _=native(json!({"op":"browser_preview_cancel"}));}
            if !layout.previews{return changed;}
        }
        // Bounded retention. Keep visible entries when moving through a large library.
        let bytes:usize=self.values.values().filter_map(|v|v["preview_image"].as_str()).map(str::len).sum();
        if self.values.len()>64 || bytes>32*1024*1024 {
            let keep:Vec<_>=layout.rows.iter().filter(|r|visible(layout,r.rect)).filter_map(|r|r.item.as_ref().and_then(key)).collect();
            self.values.retain(|k,_|keep.contains(k));
        }
        for row in layout.rows.iter().filter(|r|visible(layout,r.rect)) {
            let Some(item)=&row.item else{continue;};let Some(key)=key(item)else{continue;};
            if self.values.contains_key(&key){continue;}
            match item {
                Item::Audio(entry) if self.worker.is_none()=>{
                    let path=std::path::PathBuf::from(entry["path"].as_str().unwrap_or(""));
                    let (send,receive)=mpsc::sync_channel(1);
                    match std::thread::Builder::new().name("browser-waveform".into()).spawn(move||{
                        let result=super::drum_sample::read_timeline(&path).map(|source| {
                            let frames=source.samples.len()/source.channels;
                            super::fft_waveform::analyze(&source,0,frames,256)
                        });
                        let value=match result{Ok(wave)=>json!({"wave":wave}),Err(error)=>json!({"error":error})};
                        let _=send.send((key,value));
                    }) {Ok(_)=>self.worker=Some(receive),Err(_)=>break,}
                    break;
                },
                Item::Plugin(entry) if allow_native && self.last_plugin.is_none_or(|t|t.elapsed()>=Duration::from_millis(250))=>{
                    self.last_plugin=Some(Instant::now());
                    let value=match native(json!({"op":"browser_preview","index":entry["index"]})){
                        Ok(value)=>value,Err(error)=>json!({"error":error}),
                    };
                    self.native_pending=value["pending"]==true;
                    if !self.native_pending{self.values.insert(key,value);changed=true;}
                    break;
                },_=>{},
            }
        }
        changed
    }
    pub(crate) fn presentation(&self,layout:&Layout)->Value {
        if !layout.previews{return Value::Null;}
        let mut faces=Vec::new();let mut artwork=Vec::new();let mut images=Vec::new();let mut labels=Vec::new();
        let c=layout.scale;
        let visible_items=layout.rows.iter().filter(|r|r.item.is_some()&&visible(layout,r.rect)).count().max(1);
        let budget=(7000/visible_items).clamp(4,512);
        for row in layout.rows.iter().filter(|r|visible(layout,r.rect)) {
            let Some(item)=&row.item else{continue;};
            let r=[row.rect[0]+10.*c,row.rect[1]+34.*c,(row.rect[2]-20.*c).max(1.),row.rect[3]-48.*c];
            let face=|rect:[f64;4],color:[f64;3],alpha:f64|json!({"rect":rect,"radius":0.,"color":color,"alpha":alpha});
            match item {
                Item::Audio(_)=>{
                    if let Some(wave)=key(item).and_then(|k|self.values.get(&k)).and_then(|v|v["wave"].as_array()) {
                        faces.push(face(r,[20.,10.,15.],0.4));
                        let stride=wave.len().div_ceil((budget/2).max(1)).max(1);
                        for (i,columns) in wave.chunks(stride).enumerate(){
                            let col=columns.iter().max_by(|a,b| {
                                let peak=|v:&Value| (0..4).map(|i|v[i].as_f64().unwrap_or(0.).abs()).fold(0.,f64::max);
                                peak(a).total_cmp(&peak(b))
                            }).unwrap();
                            let rgb=super::fft_waveform::rainbow_color(col[8].as_f64().unwrap_or(0.) as f32).map(|n|n as f64*255.);
                            for channel in 0..2 {
                                let lo=columns.iter().map(|v|v[channel*2].as_f64().unwrap_or(0.)).fold(0.,f64::min);
                                let hi=columns.iter().map(|v|v[channel*2+1].as_f64().unwrap_or(0.)).fold(0.,f64::max);
                                let center=r[1]+r[3]*(0.25+channel as f64*0.5);let amp=r[3]*0.23;
                                faces.push(face([r[0]+(i*stride) as f64*r[2]/wave.len() as f64,center-hi*amp,(r[2]*columns.len() as f64/wave.len() as f64).max(0.5),((hi-lo)*amp).max(0.6)],rgb,1.));
                            }
                        }
                    } else { status(&mut labels,r,c,key(item).and_then(|k|self.values.get(&k)),"LOADING WAVEFORM"); }
                },
                Item::Midi(clip)=>{
                    faces.push(face(r,[20.,10.,15.],0.4));
                    let notes=clip["notes"].as_array();
                    let pitches:Vec<_>=notes.into_iter().flatten().filter_map(|n|n["pitch"].as_f64()).collect();
                    let low=pitches.iter().copied().fold(127.,f64::min)-2.;let high=pitches.iter().copied().fold(0.,f64::max)+2.;let range=(high-low).max(12.);
                    let length=clip["length_quarters"].as_f64().unwrap_or(4.).max(0.001);
                    let stride=notes.map_or(1,|n|n.len().div_ceil(budget).max(1));
                    for n in notes.into_iter().flatten().step_by(stride){
                        let x=n["quarter"].as_f64().unwrap_or(0.)/length;let w=n["length_quarters"].as_f64().unwrap_or(0.)/length;
                        let pitch=n["pitch"].as_f64().unwrap_or(60.);
                        faces.push(face([r[0]+x*r[2],r[1]+(high-pitch)/range*r[3],(w*r[2]).max(1.),(r[3]/range-1.).max(1.)],[255.,220.,245.],1.));
                    }
                },
                Item::Plugin(entry) if entry["stock"]=="Sidechain"=>{
                    faces.push(face(r,[20.,10.,15.],0.4));
                    status(&mut labels,r,c,None,"SIDECHAIN / DYNAMIC EQ / DUCKER");
                },
                Item::Plugin(entry) if entry["stock"]=="BalancePan"=>{
                    faces.push(face(r,[20.,10.,15.],0.4));
                    status(&mut labels,r,c,None,"BALANCE / PAN");
                },
                Item::Plugin(entry) if entry["stock"]=="VuMeter"=>{
                    faces.push(face(r,[20.,10.,15.],0.4));
                    status(&mut labels,r,c,None,"VU METER · 0 VU = −18 dBFS · MONITOR ONLY");
                },
                Item::Plugin(entry) if entry["stock"]=="Tuner"=>{
                    faces.push(face(r,[20.,10.,15.],0.4));
                    status(&mut labels,r,c,None,"TUNER · 12 / 19 / 24 / 31 / 53 EDO");
                },
                Item::Plugin(entry) if entry["stock"]=="LShaping"=>{
                    let eq=super::stock_eq::presentation(&json!({"state":{"gain_db":0,"edges":[{"frequency_hz":180,"slope_db_oct":12},{"frequency_hz":6000,"slope_db_oct":12}]},"bypassed":false,"response_db":vec![0.;97]}),[0.,36.,230.,132.],1.);
                    artwork.push(json!({"rect":r,"preview":"eq","eq":eq}));
                },
                Item::Plugin(entry) if entry["format"]=="Stock"=>{
                    faces.push(face(r,[28.,35.,39.],0.9));
                    status(&mut labels,r,c,None,entry["name"].as_str().unwrap_or("Stock plugin"));
                },
                Item::Plugin(_)=>{
                    let value=key(item).and_then(|k|self.values.get(&k));
                    if let Some(data)=value.and_then(|v|v["preview_image"].as_str()) {
                        images.push(json!({"rect":r,"png":data}));
                    }else{status(&mut labels,r,c,value,if self.native_deferred{"PAUSE TO LOAD GUI"}else{"LOADING PLUGIN GUI"});}
                },
                Item::Component(kind)=>{
                    // Same lane vocabulary: header, fader, routing sockets and content.
                    faces.push(face(r,[28.,16.,24.],0.38));
                    let lane=[r[0]+44.*c,r[1]+20.*c,(r[2]-56.*c).max(1.),r[3]-40.*c];
                    artwork.push(json!({"rect":[r[0]+8.*c,r[1]+8.*c,24.*c,r[3]-16.*c],"preview":kind}));
                    for i in 0..4 {faces.push(face([lane[0]+i as f64*lane[2]/4.,lane[1],1.,lane[3]],[255.,255.,255.],0.15));}
                    if *kind=="midi" {
                        for (i,p) in [0.6,0.35,0.5,0.2,0.4].iter().enumerate(){faces.push(face([lane[0]+i as f64*lane[2]/5.,lane[1]+p*lane[3],lane[2]*0.16,5.*c],[255.,220.,245.],0.9));}
                    }else if *kind=="meter" {
                        status(&mut labels,r,c,None,"120.000 BPM · 4/4");
                        for i in 0..17{faces.push(face([lane[0]+i as f64*lane[2]/16.,lane[1]+lane[3]*0.6,1.*c,lane[3]*if i%4==0{0.4}else{0.2}],[240.,240.,230.],0.9));}
                    }else if *kind=="cc3d" {
                        for i in 0..96{let t=i as f64/95.;let angle=t*std::f64::consts::TAU*3.;let x=lane[0]+t*lane[2]+angle.cos()*4.*c;let y=lane[1]+lane[3]*(0.5+angle.sin()*0.32);faces.push(face([x,y,2.*c,2.*c],[255.,150.+100.*t,240.-100.*t],1.));}
                    }else if *kind=="cc" || *kind=="varispeed" {
                        for i in 0..48{let t=i as f64/48.;faces.push(face([lane[0]+t*lane[2],lane[1]+(0.5+0.3*(t*6.).sin())*lane[3],lane[2]/48.+0.5,2.*c],[245.,225.,255.],1.));}
                    }else{for i in 0..32{let h=(0.1+0.65*(i as f64*1.7).sin().abs())*lane[3];faces.push(face([lane[0]+i as f64*lane[2]/32.,lane[1]+(lane[3]-h)*0.5,lane[2]/40.,h],[255.,230.,235.],0.7));}}
                },
            }
        }
        json!({"clip":layout.content,"labels":labels,"browser_faces":faces,"preview_artwork":artwork,"preview_images":images})
    }
}
fn status(labels:&mut Vec<Value>,r:[f64;4],c:f64,value:Option<&Value>,loading:&str){
    labels.push(json!({"rect":r,"text":if value.is_some_and(|v|v["error"].is_string()){"PREVIEW UNAVAILABLE"}else{loading},"size":12.*c,"center":true,"color":[255,255,255]}));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workstation::{panel_motion::{State,Edge},panel_layout::{Options,Viewport},plugin_browser};
    fn layout(full:bool,catalog:&[Value])->Layout {
        let mut motion=State::default();motion.set_all_open(true);
        if full{motion.set_fullscreen(Edge::Left,true);}motion.advance(1.);
        plugin_browser::layout(Viewport{width:1440.,height:900.,canvas_scale:1.},&motion.snapshot(),Options::default(),catalog,0,0.).unwrap()
    }
    fn plugin()->Value{json!({"name":"Test Plugin","format":"VST3","index":0,"plugin_id":"test"})}
    #[test]
    fn fullscreen_browser_all_visible_components_produce_valid_cards(){
        let mut l=layout(true,&[]);
        l.content[3]=3000.;
        let group=Cache::default().presentation(&l);
        let cards=group["preview_artwork"].as_array().unwrap();
        assert!(cards.iter().any(|c|c["preview"]=="varispeed"));
        assert!(cards.iter().all(|c|c["preview"]!="mida" && c["preview"]!="cc3d"));
        assert!(super::super::plugin_surface::valid(&json!({"groups":[group]})));
    }
    #[test]
    fn fullscreen_browser_normal_stays_compact_and_never_loads_editors(){
        let l=layout(false,&[plugin()]);assert!(!l.previews);
        assert!(l.rows.iter().filter(|r|r.item.is_some()).all(|r|(r.rect[3]-38.4*l.scale).abs()<1e-9));
        let mut cache=Cache::default();assert!(!cache.update(&l,true,|_|panic!("normal view must not load editors")));
        assert!(cache.presentation(&l).is_null());
    }
    #[test]
    fn fullscreen_browser_cards_share_picking_and_clip_at_scroll_boundary(){
        let l=layout(true,&[]);assert!(l.previews);
        let cards:Vec<_>=l.rows.iter().filter(|r|r.item.is_some()).collect();
        assert!(cards[1].rect[0]>cards[0].rect[0]);assert_eq!(cards[0].rect[1],cards[1].rect[1]);
        for card in cards{let p=[card.rect[0]+card.rect[2]*0.5,card.rect[1]+card.rect[3]*0.5];
            if p[1]<l.content[1]+l.content[3]{assert_eq!(l.hit(p),card.item);}}
        assert!(l.hit([l.content[0],l.content[1]+l.content[3]+1.]).is_none());
    }
    #[test]
    fn fullscreen_browser_native_is_once_per_entry_and_deferred_during_playback(){
        let mut l=layout(true,&[plugin()]);l.content[3]=2000.;
        let mut cache=Cache::default();cache.update(&l,false,|_|panic!("playing"));assert!(cache.values.is_empty());
        let mut calls=0;assert!(cache.update(&l,true,|request|{assert_eq!(request["op"],"browser_preview");calls+=1;Ok(json!({"preview_image":"AAAA"}))}));
        cache.update(&l,true,|_|panic!("cached"));assert_eq!(calls,1);
        let group=cache.presentation(&l);assert_eq!(group["preview_images"].as_array().unwrap().len(),1);
        assert!(crate::workstation::plugin_surface::valid(&json!({"groups":[group]})));
    }
    #[test]
    fn fullscreen_browser_fft_and_midi_are_data_driven_and_payload_valid(){
        let audio=json!({"format":"WAV","name":"Tone","path":"tone.wav"});
        let midi=json!({"format":"MIDI","name":"Notes","id":"m","length_quarters":4.,"notes":[{"quarter":1.,"length_quarters":2.,"pitch":60}]});
        let mut l=layout(true,&[json!({"name":"U SHAPING EQ","format":"Stock","stock":"LShaping"}),audio.clone(),midi]);l.content[3]=3000.;
        let source=crate::workstation::playback::Source{sample_rate:48000,channels:1,samples:((0..4800).map(|i|(i as f32*std::f32::consts::TAU*440./48000.).sin()).collect::<Vec<_>>()).into()};
        let wave=crate::workstation::fft_waveform::analyze(&source,0,4800,256);
        let mut cache=Cache::default();cache.values.insert(key(&Item::Audio(audio)).unwrap(),json!({"wave":wave}));
        let group=cache.presentation(&l);assert!(group["browser_faces"].as_array().unwrap().len()>512);
        assert!(crate::workstation::plugin_surface::valid(&json!({"groups":[group.clone()]})));
        if let Some(path)=std::env::var_os("WORMWOOD_BROWSER_PREVIEW_FIXTURE"){
            let mut groups=l.presentation(0,None).as_array().unwrap().clone();groups.push(group);
            // The real catalog uses the white engraved GPU glyphs; this isolated
            // native drawing fixture uses the same positions and font in white.
            for group in &mut groups {for label in group["labels"].as_array_mut().unwrap(){label["color"]=json!([255,255,255]);}}
            std::fs::write(path,json!({"groups":groups}).to_string()).unwrap();
        }
    }
    #[test]
    fn fullscreen_browser_pending_capture_cancels_on_return_to_extended(){
        let mut full=layout(true,&[plugin()]);full.content[3]=2000.;
        let mut cache=Cache::default();cache.update(&full,true,|_|Ok(json!({"pending":true})));
        assert!(cache.native_pending);assert!(cache.values.is_empty());
        let mut cancelled=false;cache.update(&layout(false,&[]),true,|q|{cancelled=q["op"]=="browser_preview_cancel";Ok(json!({}))});
        assert!(cancelled);assert!(!cache.native_pending);
    }
    #[test]
    fn fullscreen_browser_rejects_unbounded_or_invalid_preview_payloads(){
        for image in [json!({"rect":[0,0,10,10],"png":"file:///etc/passwd"}),json!({"rect":[0,0,-1,10],"png":"AAAA"})] {
            assert!(!crate::workstation::plugin_surface::valid(&json!({"groups":[{"clip":[0,0,100,100],"labels":[],"preview_images":[image]}]})));
        }
    }
}

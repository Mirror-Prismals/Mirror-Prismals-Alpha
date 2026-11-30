//! Original DawFaderSystem display feedback on the existing pass-through text
//! surface. It never participates in input ownership or gem appearance keys.
use serde_json::{Value,json};
fn rect(v:&Value)->Option<[f64;4]>{let a=v.as_array()?;if a.len()!=4{return None;}let mut r=[0.;4];for i in 0..4{r[i]=a[i].as_f64()?;if !r[i].is_finite(){return None;}}(r[2]>0.&&r[3]>0.).then_some(r)}
fn label(labels:&mut Vec<Value>,text:impl AsRef<str>,r:[f64;4],size:f64,center:bool,color:[f64;3]){if labels.len()<256&&r[2]>0.&&r[3]>0.{labels.push(json!({"text":super::plugin_surface::label_text(text.as_ref(),1024),"rect":r,"size":size,"center":center,"color":color}));}}
fn hz(v:f64)->String{if v>=1000.{format!("{:.1} kHz",v/1000.)}else{format!("{:.0} Hz",v.max(0.))}}
fn norm_hz(v:f64,rate:f64)->f64{if v<=0.001{0.}else{30.*(rate.max(60.)*0.5/30.).powf(v.clamp(0.,1.))}}
pub(crate) fn surface(packet:&Value,pointer:Option<[f64;2]>)->Value{
 let Some(panel)=rect(&packet["panel"])else{return Value::Null;};let mut labels=Vec::new();let mut faces=Vec::new();
 let light=[239.7,244.8,255.];
 let page=packet["page"].as_u64().unwrap_or(0);
 if page==0{
  if let (Some(content),Some(controls))=(rect(&packet["content"]),packet["controls"].as_array()){
   for f in packet["faders"].as_array().into_iter().flatten(){if let Some(caption)=rect(&f["label_rect"]){label(&mut labels,f["label"].as_str().unwrap_or(""),caption,11.,true,light);}}
   for c in controls.iter().filter(|c|c["active"]==true&&c["id"].as_str().is_some_and(|id|id.starts_with("SelectBus("))){if let Some(r)=rect(&c["rect"]){for edge in [[r[0]-2.,r[1]-2.,r[2]+4.,2.],[r[0]-2.,r[1]+r[3],r[2]+4.,2.]]{faces.push(json!({"rect":edge,"radius":0.,"alpha":1.,"color":[239.7,244.8,255.]}));}}}
   if let Some(meters)=packet["master_meters"].as_array(){for m in meters{if let Some(r)=rect(&m["rect"]){
    let text=m["label"].as_str().unwrap_or("");
    let caption=rect(&m["label_rect"]).unwrap_or([r[0]+r[2]*0.5-17.,content[1]+content[3],34.,20.]);
    let size=11f64.min(caption[2]/(text.len().max(1) as f64*0.58));
    label(&mut labels,text,caption,size,true,light);
   }}}
  }
 }
 if page==3{if let Some(outer)=rect(&packet["view"]){
  let area=[outer[0]+8.,outer[1]+8.,(outer[2]-16.).max(1.),(outer[3]-16.).max(1.)];let preview=&packet["preview"];
  if preview["id"].is_null(){label(&mut labels,"SELECT AN AUDIO CLIP TO EDIT",[outer[0],outer[1]+outer[3]*0.5-10.,outer[2],20.],15.,true,light);}
  else {
   let frames=preview["clip_frames"].as_f64().unwrap_or(0.);let rate=preview["sample_rate"].as_f64().unwrap_or(48000.);let seconds=preview["timeline_frames"].as_f64().unwrap_or(frames)/rate;
   let line=|dy:f64|[area[0]+8.,area[1]+dy-7.,(area[2]-16.).max(1.),14.];
   match packet["editor_tab"].as_str().unwrap_or(""){
    "Waveform" | "Warp"=>{
     let warp_tab=packet["editor_tab"]=="Warp";
     let entry=preview["warp"].as_array().and_then(|a|a.iter().find(|e|e["id"]==preview["id"]));
     let warped=warp_tab&&entry.is_some_and(|e|e["enabled"]==true);
     let source_start=preview["source_start_frame"].as_f64().unwrap_or(0.);
     let source_fraction=|f:f64|->Option<f64>{if !warped{return Some(f)}let markers=entry?["markers"].as_array()?;if markers.len()<2{return Some(f)}let t=f*seconds;let time=|m:&Value|m["destination_seconds"].as_f64().unwrap_or((m["source_frame"].as_f64().unwrap_or(source_start)-source_start)/rate);if t<time(&markers[0])||t>time(markers.last()?){return None}let i=markers.partition_point(|m|time(m)<=t).clamp(1,markers.len()-1);let a=&markers[i-1];let b=&markers[i];let fraction=(t-time(a))/(time(b)-time(a)).max(1e-12);Some((a["source_frame"].as_f64()?+fraction*(b["source_frame"].as_f64()?-a["source_frame"].as_f64()?)-source_start)/frames)};
     let span=packet["wave_view"].as_array();let lo=span.and_then(|a|a.first()).and_then(Value::as_f64).unwrap_or(0.);let hi=span.and_then(|a|a.get(1)).and_then(Value::as_f64).unwrap_or(1.);let width=(hi-lo).max(f64::EPSILON);
     let mut face=|r:[f64;4],color:[f64;3],alpha:f64|{faces.push(json!({"rect":r,"radius":0.,"alpha":alpha,"color":color}));};
     // Unlit waveform and bars preserve the persistent baked panel underneath.
     if let Some(wave)=preview["fft_waveform"].as_array().filter(|a|!a.is_empty()) {
      let columns=area[2].ceil().clamp(1.,2048.)as usize;
      let gain=packet["clip_gain"].as_f64().unwrap_or(1.);
      for i in 0..columns {
       let source_lo=preview["wave_view"][0].as_f64().unwrap_or(0.);let source_hi=preview["wave_view"][1].as_f64().unwrap_or(1.);
       let Some(a)=source_fraction(lo+i as f64/columns as f64*width)else{continue};
       let b=source_fraction(lo+(i+1)as f64/columns as f64*width).unwrap_or(a);
       let first=(((a-source_lo)/(source_hi-source_lo).max(1e-12)).clamp(0.,1.)*wave.len()as f64).floor()as usize;
       let last=((((b-source_lo)/(source_hi-source_lo).max(1e-12)).clamp(0.,1.)*wave.len()as f64).ceil()as usize).max(first+1).min(wave.len());
       let mut low=1f64;let mut high= -1f64;let mut rgb=[0.;3];let mut count=0.;
       for row in &wave[first.min(wave.len())..last] {
        low=low.min(row[0].as_f64().unwrap_or(0.)).min(row[2].as_f64().unwrap_or(0.));
        high=high.max(row[1].as_f64().unwrap_or(0.)).max(row[3].as_f64().unwrap_or(0.));
        for c in 0..3{rgb[c]+=row[4+c].as_f64().unwrap_or(0.);}count+=1.;
       }
       if count==0.{continue;}for c in &mut rgb{*c=*c/count*255.;}
       low=(low*gain).clamp(-1.,1.);high=(high*gain).clamp(-1.,1.);
       let y=area[1]+area[3]*0.5;
       face([area[0]+i as f64/columns as f64*area[2],y-high*area[3]*0.40,(area[2]/columns as f64).max(0.5),((high-low)*area[3]*0.40).max(1.)],rgb,1.);
      }
     }
     if let Some(a)=packet["wave_selection"].as_array(){let a0=a[0].as_f64().unwrap_or(0.);let a1=a[1].as_f64().unwrap_or(0.);let x0=((a0.min(a1)-lo)/width).clamp(0.,1.);let x1=((a0.max(a1)-lo)/width).clamp(0.,1.);face([area[0]+x0*area[2],area[1],(x1-x0)*area[2],area[3]],[89.25,209.1,242.25],0.16);}
     {
      label(&mut labels,"ZOOM",[outer[0]+5.,outer[1]-43.,outer[2]-10.,16.],10.,false,light);
      label(&mut labels,"LOOP",[outer[0]+5.,outer[1]-21.,outer[2]-10.,16.],10.,false,light);
     }
     for i in 0..=4{let f=i as f64/4.;label(&mut labels,format!("{:.6}s",(lo+f*width)*seconds),[area[0]+f*(area[2]-55.),area[1]+2.,55.,14.],10.,false,light);}
     if let Some(entry)=entry.filter(|e|e["clip_local"]==true){
      let grid_lo=if warp_tab&&warped{lo*seconds}else{super::warp_grid::time_at(entry,source_start+lo*frames).unwrap_or(lo*seconds)};
      let grid_hi=if warp_tab&&warped{hi*seconds}else{super::warp_grid::time_at(entry,source_start+hi*frames).unwrap_or(hi*seconds)};
      for (time,beat) in super::warp_grid::lines(entry,grid_lo,grid_hi,area[2]){
       let fraction=if warp_tab&&warped{time/seconds}else{(super::warp_grid::source_at(entry,time).unwrap_or(source_start)-source_start)/frames};
       let x=area[0]+(fraction-lo)/width*area[2];
       faces.push(json!({"rect":[x,area[1],if beat==0{2.}else{1.},area[3]],"radius":0.,"alpha":if beat==0{0.85}else{0.28},"color":[170.,220.,245.]}));
       if beat==0{label(&mut labels,"BEAT 1",[x+4.,area[1]+area[3]-18.,54.,15.],10.,false,light);}
      }
     }
     if warp_tab {
     let entry=preview["warp"].as_array().and_then(|a|a.iter().find(|e|e["id"]==preview["id"]));
     let text=entry.map(|e|format!("WARP {} / {} POINTS / {}",if e["enabled"]==true{"ON"}else{"OFF"},e["markers"].as_array().map_or(0,Vec::len),e["error"].as_str().unwrap_or(e["status"].as_str().unwrap_or("")))).unwrap_or_else(||"WARP MAP NOT CREATED YET  /  TOGGLE WARP TO CREATE IT".into());
     label(&mut labels,text,[area[0],area[1]+18.,area[2],14.],11.,false,light);
     let start=preview["source_start_frame"].as_f64().unwrap_or(0.);
     if let Some(markers)=entry.and_then(|e|e["markers"].as_array()) {for (i,m) in markers.iter().enumerate(){
      let f=m["source_frame"].as_f64().unwrap_or(-1.);if f<start||f>start+frames||frames<=0.{continue;}
      let time=if warped{m["destination_seconds"].as_f64().unwrap_or((f-start)/rate)}else{(f-start)/rate};let fraction=(time/seconds-lo)/width;if !(0. ..=1.).contains(&fraction){continue;}let x=area[0]+fraction*area[2];let selected=packet["warp_selected"].as_u64()==Some(i as u64)||packet["warp_selection"].as_array().is_some_and(|a|a.iter().any(|v|v.as_u64()==Some(i as u64)));let color=if selected{light}else{[242.25,191.25,76.5]};
      if markers.len()<=2048{faces.push(json!({"rect":[x-1.,area[1],1.,area[3]],"radius":0.,"alpha":if selected{0.9}else{0.35},"color":color}));}
      faces.push(json!({"rect":[x-6.,area[1],12.,12.],"radius":0.,"alpha":1.,"color":color,"chevron":true}));
      if selected || i==0 || i+1==markers.len() || markers.len()<20 {label(&mut labels,if i==0||i+1==markers.len(){"FIXED".to_owned()}else{format!("{}",i)},[x-20.,area[1]+32.,40.,14.],10.,true,color);}
     }}
     }
    },
    "Spectral"=>{
     label(&mut labels,"DRAG A TIME / FREQUENCY REGION, THEN ATTENUATE  /  DISPLAY UPDATES FROM PROCESSED AUDIO",line(13.),10.,false,light);
     if let Some(s)=packet["spectral_selection"].as_array().filter(|a|a.len()==4){let n=|i:usize|s[i].as_f64().unwrap_or(0.);label(&mut labels,format!("SELECT {:.2}s  /  {} - {}  /  {:.0} dB",(n(1)-n(0)).abs()*seconds,hz(norm_hz(n(2).min(n(3)),rate)),hz(norm_hz(n(2).max(n(3)),rate)),packet["attenuation_db"].as_f64().unwrap_or(0.)),line(27.),10.,false,light);}
     if let Some([x,y])=pointer.filter(|p|p.iter().all(|v|v.is_finite())&&p[0]>=area[0]&&p[0]<=area[0]+area[2]&&p[1]>=area[1]&&p[1]<=area[1]+area[3]){
      for r in [[x-0.45,area[1],0.9,area[3]],[area[0],y-0.45,area[2],0.9]]{faces.push(json!({"rect":r,"radius":0.,"alpha":1.,"color":[234.6,244.8,255.]}));}
      label(&mut labels,format!("{:.2}s  /  {}",(x-area[0])/area[2]*seconds,hz(norm_hz(1.-(y-area[1])/area[3],rate))),[(x+8.).min(area[0]+area[2]-150.).max(area[0]),(y-14.).max(area[1]+6.),150f64.min(area[2]),14.],10.,false,light);
     }
    },_=>{}
   }
  }
 }}
 if let Some(notice)=packet["notice"].as_str(){label(&mut labels,notice,[panel[0]+8.,panel[1]+panel[3]-22.,(panel[2]-16.).max(1.),18.],11.,false,light);}
 if labels.is_empty()&&faces.is_empty(){Value::Null}else{json!({"clip":panel,"labels":labels,"browser_faces":faces})}
}
#[cfg(any(target_os = "ios", test))]
pub(crate) fn offline_insert_surface(packet: &Value, plugins: &Value, document: &Value, selected: Option<&str>) -> Value {
    if packet["page"] != 1 || plugins["desktop_host_required"] != true {
        return Value::Null;
    }
    let Some(content) = rect(&packet["content"]) else { return Value::Null };
    let tracks = document["tracks"].as_array().into_iter().flatten();
    let buses = document["buses"].as_array().into_iter().flatten();
    let track = selected.and_then(|id| tracks.clone().chain(buses).find(|t| t["id"] == id))
        .or_else(|| tracks.clone().find(|t| t["kind"] == "audio"))
        .or_else(|| tracks.clone().find(|t| t["kind"] == "midi"))
        .or_else(|| document["buses"].as_array()?.iter().find(|b| b["kind"] == "channel" || b["kind"] == "mix"));
    let Some(track) = track else { return Value::Null };
    let inserts: Vec<_> = plugins["inserts"].as_array().into_iter().flatten()
        .filter(|row| row["track"] == track["id"] && row["available"] == false).collect();
    let scale = super::settings::font_scale();
    let line = 19. * scale;
    let capacity = (((content[3] - 8.) / line).floor() as usize).min(256);
    if inserts.is_empty() || capacity < 2 || content[2] <= 8. {
        return Value::Null;
    }

    let area = |row: usize| [content[0] + 4., content[1] + 4. + line * row as f64, content[2] - 8., line];
    let mut labels = Vec::new();
    label(&mut labels, "Desktop host offline", area(0), 12., false, [255., 222., 171.]);
    let count = if inserts.len() < capacity { inserts.len() } else { capacity.saturating_sub(2) };
    for (i, row) in inserts.iter().take(count).enumerate() {
        let name = row["name"].as_str().filter(|s| !s.is_empty()).unwrap_or("Plug-in");
        let context = match (row["chain"] == "preamp", row["bypassed"] == true) {
            (true, true) => "Bypassed record FX · ",
            (true, false) => "Record FX · ",
            (false, true) => "Bypassed · ",
            (false, false) => "",
        };
        label(&mut labels, format!("{context}{name}"), area(i + 1), 11., false, [239.7, 244.8, 255.]);
    }
    if inserts.len() > count {
        label(&mut labels, format!("+{} more on desktop", inserts.len() - count), area(count + 1), 11., false, [239.7, 244.8, 255.]);
    }
    let background=[content[0],content[1],content[2],8. + line * labels.len() as f64];
    json!({"clip":content,"labels":labels,"browser_faces":[{"rect":background,"radius":3.,"alpha":0.9,"color":[33.,24.,17.]}]})
}

#[cfg(test)]mod tests{
 use super::*;
 #[test]
 fn mixer_meter_captions_stay_outside_the_live_spectra() {
  use super::super::{bottom_panel, bottom_panel_adapter};
  let context=bottom_panel::Context {buses:vec![json!({"id":"matrix","kind":"matrix","input":"L"}),json!({"id":"mix","kind":"mix"})],..Default::default()};
  for horizontal in [false,true] {
   let mut state=bottom_panel::State::default();state.horizontal=horizontal;
   let panel=bottom_panel::Rect{x:20.,y:30.,w:if horizontal{300.}else{900.},h:if horizontal{900.}else{300.}};
   let layout=state.layout(panel,&context);
   let packet=bottom_panel_adapter::presentation(&state,&layout);
   let display=surface(&packet,None);
   for (meter,label) in packet["master_meters"].as_array().unwrap().iter().zip(display["labels"].as_array().unwrap()) {
    let m=rect(&meter["rect"]).unwrap();let c=rect(&label["rect"]).unwrap();
    assert_eq!(label["text"],meter["label"]);
    if horizontal {assert!(c[0]+c[2]<=m[0]);} else {assert!(c[1]>=m[1]+m[3]);}
    assert!(c[0]>=panel.x&&c[1]>=panel.y&&c[0]+c[2]<=panel.x+panel.w&&c[1]+c[3]<=panel.y+panel.h);
   }
  }
 }
 #[test]
 fn offline_insert_list_keeps_bypassed_and_preamp_context() {
    let packet = json!({"page":1,"content":[200.,40.,410.,220.]});
    let document = json!({"tracks":[{"id":"guitar","kind":"audio"},{"id":"synth","kind":"midi"}]});
    let plugins = json!({"desktop_host_required":true,"inserts":[
        {"track":"guitar","name":"Amplifier","available":false},
        {"track":"guitar","name":"Gate","chain":"preamp","available":false,"bypassed":true},
        {"track":"synth","name":"Keys","available":false}]});
    let surface = offline_insert_surface(&packet, &plugins, &document, None);
    assert!(super::super::plugin_surface::valid(&json!({"groups":[surface.clone()]})));
    let labels = surface["labels"].as_array().unwrap();
    assert_eq!(labels.len(), 3);
    assert_eq!(labels[0]["text"], "Desktop host offline");
    assert_eq!(labels[1]["text"], "Amplifier");
    assert_eq!(labels[2]["text"], "Bypassed record FX · Gate");
    let surface = offline_insert_surface(&packet, &plugins, &document, Some("synth"));
    assert_eq!(surface["labels"][1]["text"], "Keys");
    assert!(offline_insert_surface(&json!({"page":0,"content":packet["content"]}),&plugins,&document,None).is_null());
 }
 #[test]fn empty_editor_and_visible_notices_use_original_prompt(){let p=json!({"page":3,"panel":[0.,0.,800.,300.],"view":[120.,80.,650.,190.],"notice":"Microphone service unavailable"});let s=surface(&p,None);assert!(super::super::plugin_surface::valid(&json!({"groups":[s.clone()]})));assert_eq!(s["labels"][0]["text"],"SELECT AN AUDIO CLIP TO EDIT");assert_eq!(s["labels"].as_array().unwrap().len(),2);}
 #[test]fn warp_overlay_shows_source_and_draggable_markers_without_a_background(){
  let p=json!({"page":3,"panel":[0.,0.,800.,300.],"view":[120.,80.,650.,190.],"editor_tab":"Warp","warp_selected":1,"preview":{"id":"c","clip_frames":48000,"sample_rate":48000,"source_start_frame":1000,"waveform":[[-0.5,0.5]],"warp":[{"id":"c","enabled":true,"markers":[{"source_frame":1000},{"source_frame":25000},{"source_frame":49000}]}]}});
  let s=surface(&p,None);let faces=s["browser_faces"].as_array().unwrap();
  assert!(faces.iter().any(|f|f["rect"]==json!([444.,88.,1.,174.]) && f["color"]==json!([239.7,244.8,255.])));
  assert_eq!(faces.iter().filter(|f|f["chevron"]==true).count(),3);
  assert!(!faces.iter().any(|f|f["rect"]==json!([120.,80.,650.,190.])));
  assert!(super::super::plugin_surface::valid(&json!({"groups":[s]})));
 }
 #[test]fn spectral_hover_is_live_and_never_mutates_the_optical_packet(){let p=json!({"page":3,"panel":[0.,0.,800.,300.],"view":[120.,80.,650.,190.],"editor_tab":"Spectral","preview":{"id":"c","clip_frames":48000,"sample_rate":48000}});let before=p.clone();let a=surface(&p,None);let b=surface(&p,Some([300.,150.]));assert_eq!(p,before);assert_eq!(b["browser_faces"].as_array().unwrap().len(),2);assert_ne!(a,b);assert!(super::super::plugin_surface::valid(&json!({"groups":[b]})));}
}

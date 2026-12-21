//! A bounded, unlit thumbnail of the owning timeline. It never changes audio
//! or the document: the red window is the visible time interval; a separate
//! amber band marks the loop range.
use serde_json::{json,Value};

pub(crate) fn extent(clips:&[Value], include_zero:bool)->[f64;2] {
    let mut lo=if include_zero{0.}else{f64::INFINITY};let mut hi=f64::NEG_INFINITY;
    for c in clips {
        let Some(start)=c["start_seconds"].as_f64().filter(|n|n.is_finite())else{continue;};
        let Some(duration)=c["duration_seconds"].as_f64().filter(|n|n.is_finite()&&*n>0.)else{continue;};
        lo=lo.min(start);hi=hi.max(start+duration);
    }
    if !lo.is_finite()||!hi.is_finite()||hi<=lo {[0.,16.]}else{[lo,hi]}
}
/// Storage padding before the first clip is not an overview landmark.
/// Always include musical zero, even if every clip finishes before it.
pub(crate) fn arrangement_extent(clips: &[Value], zero: f64) -> [f64; 2] {
    if clips.is_empty() { return [zero, zero + 16.]; }
    let [a, b] = extent(clips, false);
    [a.min(zero), b.max(zero)]
}
/// Cardinal's adaptive time spacing, with a pixel budget for readable labels.
/// These are elapsed seconds, never beat/bar positions.
pub(crate) fn time_labels(start:f64,span:f64,width:f64)->Vec<(f64,String)> {
    if !start.is_finite() || !span.is_finite() || !width.is_finite() || span<=0. || width<=0. {return vec![];}
    let target=span/(width/90.).clamp(1.,10.);
    let steps=[0.001,0.002,0.005,0.01,0.02,0.05,0.1,0.2,0.5,1.,2.,5.,10.,30.,60.,120.,300.,600.,900.,1800.,3600.];
    let step=steps.into_iter().find(|s|*s>=target).unwrap_or(3600.);
    let first=(start/step).ceil()*step;
    (0..32).map(|i|first+i as f64*step).take_while(|t|*t<=start+span).map(|t|{
        let t=if t.abs()<step*1e-6 {0.}else{t};
        let text=if step<1. {format!("{t:.3}s")}else{format!("{t:.0}s")};
        ((t-start)/span,text)
    }).collect()
}
fn rect(v:&Value)->Option<[f64;4]>{
    let r: [f64;4]=serde_json::from_value(v.clone()).ok()?;
    (r.iter().all(|n|n.is_finite())&&r[2]>0.&&r[3]>0.).then_some(r)
}
/// Generic UI overlays do not share the baked panels' depth buffer. Restrict
/// the main timeline overview to its exposed opening, leaving every source
/// face and label at the same position and scale.
pub(crate) fn clip_to_opening(mut group:Value,opening:[f64;4])->Value {
    let Some(source)=rect(&group["clip"])else{return Value::Null;};
    if opening.iter().any(|v|!v.is_finite())||opening[2]<=0.||opening[3]<=0. {return Value::Null;}
    let left=source[0].max(opening[0]);
    let top=source[1].max(opening[1]);
    let right=(source[0]+source[2]).min(opening[0]+opening[2]);
    let bottom=(source[1]+source[3]).min(opening[1]+opening[3]);
    if right<=left||bottom<=top{return Value::Null;}
    group["clip"]=json!([left,top,right-left,bottom-top]);
    group
}
pub(crate) fn surface(bars:&Value,clips:&[Value],tracks:&[Value])->Value {
    let Some(r)=rect(&bars["overview"])else{return Value::Null;};
    let Some(window)=rect(&bars["overview_window"])else{return Value::Null;};
    let overview_bounds=r;
    let Some(lo)=bars["overview_start_seconds"].as_f64()else{return Value::Null;};
    let Some(hi)=bars["overview_end_seconds"].as_f64().filter(|n|n.is_finite()&&*n>lo)else{return Value::Null;};
    let x=|t:f64|(r[0]+(t-lo)/(hi-lo)*r[2]).clamp(r[0],r[0]+r[2]);
    let mut faces=Vec::new();
    let mut face=|bounds:[f64;4],color:[f64;3],alpha:f64|{
        if bounds[2]>0.&&bounds[3]>0.{faces.push(json!({"rect":bounds,"color":color,"alpha":alpha,"radius":0.}));}
    };
    face(r,[8.,10.,14.],0.32);
    let row_count=tracks.len().max(1);let row_height=(r[3]-6.)/row_count as f64;
    let budget=(3000/clips.len().max(1)).clamp(2,48);
    for source_clip in clips.iter().take(super::limits::CLIPS) {
        // At high densities keep every clip visible within the shared surface
        // budget. Individual waveform bars would be narrower than a pixel.
        if clips.len()>1500 {
            let start=source_clip["start_seconds"].as_f64().unwrap_or(0.);
            let end=start+source_clip["duration_seconds"].as_f64().unwrap_or(0.);
            if end>lo && start<hi {
                let row=tracks.iter().position(|t|t["id"]==source_clip["track"]).unwrap_or(0);
                face([x(start),r[1]+3.+row as f64*row_height,(x(end)-x(start)).max(0.5),row_height.max(0.6)],[161.,189.,195.],0.65);
            }
            continue;
        }
        let mut projected=source_clip.clone();super::clip_editing::display_notes(&mut projected,lo,hi);let c=&projected;
        let Some(start)=c["start_seconds"].as_f64()else{continue;};
        let Some(duration)=c["duration_seconds"].as_f64().filter(|n|*n>0.)else{continue;};
        let a=x(start);let b=x(start+duration);if b<=a{continue;}
        let row=tracks.iter().position(|t|t["id"]==c["track"]).unwrap_or(0);
        let top=r[1]+3.+row as f64*row_height;let h=row_height.max(0.6);
        let color=match c["kind"].as_str(){Some("midi")=>[145.,207.,242.],Some("cc"|"cc3d")=>[224.,169.,237.],_=>[161.,189.,195.]};
        face([a,top,(b-a).max(0.5),h],color,0.22);
        if c["kind"]=="midi" {
            let notes=c["notes"].as_array();let bpm=c["bpm"].as_f64().unwrap_or(120.);
            let stride=notes.map_or(1,|v|v.len().div_ceil(budget).max(1));
            for n in notes.into_iter().flatten().step_by(stride){
                let t=start+n["quarter"].as_f64().unwrap_or(0.)*60./bpm;
                let end=t+n["length_quarters"].as_f64().unwrap_or(0.1)*60./bpm;
                let y=top+(1.-n["pitch"].as_f64().unwrap_or(60.).clamp(0.,127.)/127.)*(h-1.).max(0.);
                face([x(t),y,(x(end)-x(t)).max(0.6),0.8],color,0.9);
            }
        }else if let Some(wave)=c["fft_waveform"].as_array().or_else(||c["rainbow_waveform"].as_array()).filter(|v|!v.is_empty()){
            let stride=wave.len().div_ceil(budget).max(1);
            for (i,bin) in wave.iter().enumerate().step_by(stride){
                let peak=(0..4).filter_map(|j|bin[j].as_f64()).map(f64::abs).fold(0.,f64::max).clamp(0.,1.);
                let amp=(h*peak).max(0.65);face([a+(b-a)*i as f64/wave.len()as f64,top+(h-amp)*0.5,((b-a)*stride as f64/wave.len()as f64).max(0.6),amp],color,0.8);
            }
        }else if c["kind"]=="cc" || c["kind"]=="cc3d" {
            let generator=(c["kind"]=="cc3d").then(||super::automation_3d::parse(&c["generator"],duration).ok()).flatten();
            let points=c["points"].as_array().and_then(|_|super::automation::parse(&c["points"],duration).ok());
            for i in 0..budget {
                let t=duration*i as f64/(budget-1).max(1)as f64;
                let value=generator.as_ref().map(|g|g.evaluate(t).wrapped).or_else(||points.as_ref().map(|p|super::automation::evaluate(p,t))).unwrap_or(0.5);
                face([x(start+t),top+(1.-value)*h,0.8,0.8],color,0.9);
            }
        }
    }
    // Keep the loop range visible in miniature even when it is disabled, as
    // the full-size loop bar remains visible in that state. The amber range
    // stays distinct from the red viewport outline.
    if let (Some(loop_start),Some(loop_end))=(bars["loop_start_seconds"].as_f64(),bars["loop_end_seconds"].as_f64()) {
        if loop_start.is_finite()&&loop_end.is_finite()&&loop_end>loop_start {
            let a=x(loop_start);let b=x(loop_end);
            if b>a {
                let enabled=bars["loop_enabled"]==true;
                face([a,r[1],b-a,r[3]],[255.,184.,72.],if enabled{0.13}else{0.06});
                for edge in [a,b] {face([edge-0.6,r[1],1.2,r[3]],[255.,184.,72.],if enabled{0.95}else{0.42});}
            }
        }
    }
    // The moving/resizing window is the red hologram outline. Never paint an
    // ivory gem under it or fill the viewport so opaquely it hides the content.
    let [a,b,w,h]=window;let red=super::cardinal_theme::indicator_color(3).map(|c|[c[0]as f64*255.,c[1]as f64*255.,c[2]as f64*255.]).unwrap_or([255.,40.,48.]);
    for (thickness,alpha) in [(3.0_f64,0.12),(1.0_f64,0.95)] {
        let t=thickness.min(h*0.5).min(w*0.5);
        for bounds in [[a,b,w,t],[a,b+h-t,w,t],[a,b,t,h],[a+w-t,b,t,h]]{face(bounds,red,alpha);}
    }
    let mut labels=Vec::new();
    if let Some(playhead)=bars["playhead_seconds"].as_f64().filter(|t|t.is_finite()&&*t>=lo&&*t<=hi){
        let px=x(playhead);
        face([px-0.7,r[1],1.4,r[3]],[255.,82.,72.],0.95);
        face([px-3.,r[1]-2.,6.,2.],[255.,82.,72.],0.95);
    }
    let mut bounds=overview_bounds;
    if let Some(zoom)=rect(&bars["zoom"]).filter(|z|*z!=overview_bounds){
        let start=bars["view_start_seconds"].as_f64().unwrap_or(lo);
        let span=bars["view_span_seconds"].as_f64().unwrap_or(hi-lo);
        for (fraction,text) in time_labels(start,span,zoom[2]){labels.push(json!({"text":text,"rect":[zoom[0]+(fraction*zoom[2]-22.).clamp(0.,(zoom[2]-44.).max(0.)),zoom[1]+7.,44.,12.],"size":9.,"center":true,"color":[255.,255.,255.]}));}
        let left=bounds[0].min(zoom[0]);let top=bounds[1].min(zoom[1]);let right=(bounds[0]+bounds[2]).max(zoom[0]+zoom[2]);let bottom=(bounds[1]+bounds[3]).max(zoom[1]+zoom[3]);bounds=[left,top,right-left,bottom-top];
    }
    json!({"clip":bounds,"labels":labels,"browser_faces":faces})
}
#[cfg(test)]mod tests {
 use super::*;
 #[test] fn seconds_ruler_crosses_zero_and_adapts_to_zoom(){let labels=time_labels(-4.,8.,800.);assert!(labels.iter().any(|(_,s)|s=="-2s"));assert!(labels.iter().any(|(_,s)|s=="0s"));assert!(labels.iter().any(|(_,s)|s=="2s"));assert!(time_labels(-0.01,0.02,800.).iter().any(|(_,s)|s.contains(".00")));assert!(time_labels(0.,f64::NAN,800.).is_empty());}

 #[test]fn only_zoom_has_a_white_time_scale(){
  let bars=json!({"overview":[0.,0.,800.,26.],"overview_window":[50.,0.,50.,26.],
   "overview_start_seconds":0.,"overview_end_seconds":16.,"zoom":[0.,36.,800.,26.],
   "view_start_seconds":8.,"view_span_seconds":1.});
  let group=surface(&bars,&[],&[]);
  let labels=group["labels"].as_array().unwrap();
  assert!(!labels.is_empty());
  for label in labels {
   assert_eq!(label["color"],json!([255.,255.,255.]));
   assert!(label["rect"][1].as_f64().unwrap()>=36.);
   let x=label["rect"][0].as_f64().unwrap();
   assert!(x>=0. && x+44.<=800.);
  }
 }
 #[test]fn overview_is_bounded_and_uses_real_midi_and_waveform_data(){
  let clips=vec![json!({"kind":"midi","track":"m","start_seconds":2.,"duration_seconds":4.,"bpm":120.,"notes":[{"quarter":1.,"length_quarters":1.,"pitch":60}]}),json!({"kind":"audio","track":"a","start_seconds":8.,"duration_seconds":2.,"fft_waveform":[[-0.5,0.5,-0.2,0.2]]})];
  assert_eq!(extent(&clips,true),[0.,10.]);
  let bars=json!({"overview":[0.,0.,300.,26.],"overview_window":[20.,0.,80.,26.],"overview_start_seconds":0.,"overview_end_seconds":16.});
  let group=surface(&bars,&clips,&[json!({"id":"m"}),json!({"id":"a"})]);
  assert!(super::super::plugin_surface::valid(&json!({"groups":[group.clone()]})));
  assert!(group["browser_faces"].as_array().unwrap().len()>10);
  assert!(surface(&Value::Null,&clips,&[]).is_null());
 }
 #[test]fn exposed_opening_changes_only_the_overview_clip(){
  let original=json!({"clip":[10.,20.,200.,80.],"labels":[{"rect":[20.,30.,40.,12.],"text":"4s"}],"browser_faces":[{"rect":[10.,20.,200.,80.],"color":[8.,10.,14.],"alpha":0.32,"radius":0.}]});
  let mut expected=original.clone();expected["clip"]=json!([50.,40.,100.,60.]);
  assert_eq!(clip_to_opening(original.clone(),[50.,40.,100.,100.]),expected);
  assert_eq!(clip_to_opening(original.clone(),[0.,0.,300.,200.]),original);
  for opening in [[210.,20.,10.,10.],[0.,100.,20.,20.],[10.,20.,0.,80.],[f64::NAN,20.,20.,80.]] {
   assert!(clip_to_opening(original.clone(),opening).is_null());
  }
  assert!(clip_to_opening(Value::Null,[0.,0.,100.,100.]).is_null());
 }
 #[test]fn main_overview_clip_tracks_native_intermediate_and_overview_panel_openings(){
  use super::super::{panel_layout::{Options,Viewport},panel_motion::Snapshot,piano_roll_scene};
  for scale in [1.,0.8,0.61] {
   let view=Viewport{width:1280.,height:720.,canvas_scale:scale};
   for swap_sides in [false,true] {for swap_horizontal in [false,true] {
    let motion=Snapshot{open:[true;4],extensions:[1.;4],opening_order:[4,1,2,3],..Snapshot::default()};
    let options=Options{swap_sides,swap_horizontal,..Options::default()};
    let opening=piano_roll_scene::canvas(view,&motion,options).unwrap();
    assert!(opening.width>0.&&opening.height>0.);
    // Deliberately cover the entire viewport: only the actual opening survives.
    let source=json!({"clip":[0.,0.,view.width,view.height],"labels":[],"browser_faces":[{"rect":[0.,0.,view.width,view.height],"color":[255.,40.,48.],"alpha":0.95,"radius":0.}]});
    let clipped=clip_to_opening(source.clone(),[opening.left,opening.top,opening.width,opening.height]);
    let clip:[f64;4]=serde_json::from_value(clipped["clip"].clone()).unwrap();
    for (actual,expected) in clip.into_iter().zip([opening.left,opening.top,opening.width,opening.height]) {
     assert!((actual-expected).abs()<1e-9);
    }
    assert_eq!(clipped["browser_faces"],source["browser_faces"]);
    assert!(super::super::plugin_surface::valid(&json!({"groups":[clipped]})));
   }}
  }
 }
}

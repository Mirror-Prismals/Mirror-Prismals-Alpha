use super::{document::{State, dispatch}, panel_layout::{Options, Viewport}, piano_roll::Input, track_io};
use serde_json::{Value, json};

fn edit(s: &mut State, hook: &str, mut v: Value) -> Value {
    v["document_revision"]=json!(s.revision);dispatch(s,hook,&v).unwrap()
}
fn setup() -> State {
    let mut s=State::default();
    edit(&mut s,"PutTrack",json!({"id":"audio","name":"Audio","kind":"audio"}));
    edit(&mut s,"SetTrackMix",json!({"id":"audio","output_bus_l":"L","output_bus_r":"R"}));
    edit(&mut s,"PutSource",json!({"id":"dc","sample_rate":8000,"channels":1,"samples":vec![1.;2000]}));
    edit(&mut s,"PutClip",json!({"id":"tone","track":"audio","kind":"audio","source":"dc","source_offset_seconds":0.,"start_seconds":0.,"duration_seconds":0.25}));
    edit(&mut s,"PutTrack",json!({"id":"cc","name":"CC","kind":"cc"}));
    edit(&mut s,"SetCcTarget",json!({"id":"cc","target":{"track":"audio","parameter":"gain"}}));
    edit(&mut s,"PutClip",json!({"id":"curve","track":"cc","kind":"cc","start_seconds":0.,"duration_seconds":0.25,"points":[{"offset_seconds":0.,"value":0.},{"offset_seconds":0.25,"value":1.}]}));
    s
}
fn render(s:&mut State,start:u64,frames:u64)->Value {
    edit(s,"RenderRange",json!({"sample_rate":8000,"start_frame":start,"frames":frames}))
}
#[test]
fn cc_mod_changes_actual_fader_pcm_preserves_target_and_survives_undo() {
    let mut s=setup();
    assert_eq!(edit(&mut s,"Snapshot",Value::Null)["tracks"][1]["cc_mod"],false);
    let linear=render(&mut s,500,1)["lsffr"][0][0].as_f64().unwrap();
    edit(&mut s,"SetTrackMix",json!({"id":"cc","cc_action":"mod"}));
    assert_eq!(s.tracks["cc"].gain_target.as_deref(),Some("audio"));
    let curved=render(&mut s,500,1)["lsffr"][0][0].as_f64().unwrap();
    let gain=|v:f64|10f64.powf((-60.+(v-0.02)/0.98*65.)/20.);
    assert!((linear-gain(0.25)).abs()<1e-6);
    assert!((curved-gain(0.15625)).abs()<1e-6);
    let whole=render(&mut s,0,1000)["lsffr"].as_array().unwrap().clone();
    let mut blocks=render(&mut s,0,333)["lsffr"].as_array().unwrap().clone();
    blocks.extend(render(&mut s,333,667)["lsffr"].as_array().unwrap().iter().cloned());
    assert_eq!(whole,blocks);
    edit(&mut s,"Undo",json!({}));assert!(!s.tracks["cc"].cc_mod);
    assert_eq!(render(&mut s,500,1)["lsffr"][0][0].as_f64().unwrap(),linear);
    edit(&mut s,"Redo",json!({}));assert!(s.tracks["cc"].cc_mod);
    edit(&mut s,"AudioPlaylist",json!({"id":"cc","action":"new"}));
    let child=s.track_order[2].clone();assert!(s.tracks[&child].cc_mod);
    edit(&mut s,"SetTrackMix",json!({"id":child,"cc_action":"mod"}));
    assert!(s.tracks["cc"].cc_mod);assert!(!s.tracks[&child].cc_mod);
    let revision=s.revision;
    assert!(dispatch(&mut s,"SetTrackMix",&json!({"document_revision":revision-1,"id":"cc","cc_action":"mod"})).is_err());
    assert!(s.tracks["cc"].cc_mod);
}
#[test]
fn cc_mod_drives_stage_lights_at_the_display_curve_value() {
    let mut s=setup();
    edit(&mut s,"SetTrackMix",json!({"id":"cc","cc_action":"target_lane_pick","cc_lane":{"kind":"workspace"}}));
    assert_eq!(super::stage_lighting::evaluate(&s,0.0625)[0][3],0.25);
    edit(&mut s,"SetTrackMix",json!({"id":"cc","cc_action":"mod"}));
    assert_eq!(super::stage_lighting::evaluate(&s,0.0625)[0][3],0.15625);
}
#[test]
fn cc_mod_first_page_toggle_uses_existing_deferred_button_and_active_state() {
    let mut ui=track_io::Ui::default();let motion=super::panel_motion::State::default().snapshot();
    let view=Viewport{width:1600.,height:1000.,canvas_scale:1.};let options=Options::default();
    let mut doc=json!({"revision":7,"tracks":[{"id":"cc","kind":"cc","cc_mod":false}]});
    ui.update(&doc,&Input::default(),view,&motion,options,0,false,false,0.).unwrap();
    let controls=ui.presentation()["controls"].as_array().unwrap().clone();
    let button=controls.iter().find(|c|c["key"]=="mod").unwrap();
    assert_eq!(button["text"],"MOD");assert_eq!(button["active"],false);
    let r:[f64;4]=serde_json::from_value(button["rect"].clone()).unwrap();
    let mut input=Input{pointer:Some([r[0]+r[2]/2.,r[1]+r[3]/2.]),left:true,..Default::default()};
    assert!(ui.update(&doc,&input,view,&motion,options,0,false,false,0.).unwrap().is_none());
    input.left=false;assert!(ui.update(&doc,&input,view,&motion,options,0,false,false,0.).unwrap().is_none());
    let action=ui.update(&doc,&input,view,&motion,options,0,false,false,0.).unwrap().unwrap();
    assert_eq!(action,json!({"document_revision":7,"id":"cc","cc_action":"mod"}));
    doc["tracks"][0]["cc_mod"]=json!(true);
    ui.refresh(&doc,view,&motion,options,0,false,0.).unwrap();
    assert!(ui.presentation()["controls"].as_array().unwrap().iter().any(|c|c["key"]=="mod"&&c["active"]==true));
    ui.page=1;ui.refresh(&doc,view,&motion,options,0,false,0.).unwrap();
    assert!(!ui.presentation()["controls"].as_array().unwrap().iter().any(|c|c["key"]=="mod"));
}

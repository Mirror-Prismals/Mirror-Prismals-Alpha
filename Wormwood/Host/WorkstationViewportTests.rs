// Real registered Step input and snapshot path, with the graphics test driver.
#[cfg(target_os="macos")]
#[test]
fn workstation_browser_starts_enabled_without_access_popup() {
    let mut h=traced_host();
    let started=h.invoke("AudioWorkstationSystem.Begin",Value::Null).unwrap();
    assert_eq!(started["browser_enabled"],true);
    let active=workstation_bubble_step(&mut h,Value::Null);
    assert_eq!(active["browser_enabled"],true);
    assert_eq!(h.graphics.workstation_frame.as_ref().unwrap()[116][3],0.);
    workstation_bubble_close(&mut h);workstation_bubble_remove_trace(h);
}

#[test]
fn workstation_audio_clip_refreshes_after_overview_document_change() {
    let mut h=traced_host();
    workstation_bubble_begin(&mut h);
    let step=|h:&mut Host,scale:f64| h.invoke("AudioWorkstationSystem.Step",json!({
        "dt":1.,"aspect":1280./720.,"viewport":[1280.,720.],"framebuffer":[1280.,720.],
        "canvas_scale":scale,"keys":[false,false,false,false,false],"editor":{}})).unwrap();
    for scale in [0.61,1.] {step(&mut h,scale);}
    // Settle all layout work before an audio document arrives between Steps.
    step(&mut h,1.);
    assert_eq!(h.graphics.workstation_frame.as_ref().unwrap()[248][0],0.);
    for (hook,mut edit) in [
        ("PutSource",json!({"id":"overview-source","sample_rate":8000,"channels":1,"samples":vec![0.25;8000]})),
        ("PutClip",json!({"id":"overview-clip","track":"","kind":"audio","source":"overview-source","lane":0.25,"start_seconds":1.,"duration_seconds":1.,"source_offset_seconds":0.})),
    ] {
        edit["document_revision"]=workstation_bubble_snapshot(&mut h)["revision"].clone();
        h.invoke(&format!("WorkstationDataSystem.{hook}"),edit).unwrap();
    }
    let state=step(&mut h,1.);
    assert!(state["arrangement_error"].is_null());
    let frame=h.graphics.workstation_frame.as_ref().unwrap();
    assert_eq!(frame[248][0],1.,"accepted audio must reach the next visual frame without another gesture");
    for scale in [0.61,1.] {
        step(&mut h,scale);
        let frame=h.graphics.workstation_frame.as_ref().unwrap();
        assert_eq!(frame[248][0],1.,"overview transitions must retain the audio clip");
        let at=frame[248][1] as usize;
        let pose=frame[at];let shape=frame[at+2];let clip=frame[249];
        assert!(pose[3]>0. && shape[0]>0.);
        assert!(pose[0]<clip[2] && pose[0]+shape[0]*pose[3]>clip[0]);
        assert!(pose[1]>clip[1] && pose[1]<clip[3]);
    }
    workstation_bubble_close(&mut h);
    workstation_bubble_remove_trace(h);
}

#[test]
fn workstation_viewports_page_switches_tracks_without_document_edits() {
    use crate::workstation::{
        panel_layout::{Options, Viewport},
        panel_motion, plugin_browser,
    };
    let mut h = traced_host();
    workstation_bubble_begin(&mut h);
    for (id, kind, name) in [
        ("viewport-a", "audio", "Audio 1"),
        ("viewport-b", "midi", "Midi 1"),
    ] {
        let s = workstation_bubble_snapshot(&mut h);
        h.invoke(
            "WorkstationDataSystem.PutTrack",
            json!({"document_revision":s["revision"],"id":id,"kind":kind,"name":name}),
        )
        .unwrap();
    }
    workstation_bubble_step(&mut h, Value::Null);
    let original = workstation_bubble_snapshot(&mut h);
    let mut motion = panel_motion::State::default();
    motion.set_all_open(true);
    motion.advance(1.);
    let view = Viewport {
        width: 1280.,
        height: 720.,
        canvas_scale: 1.,
    };
    let l =
        plugin_browser::layout(view, &motion.snapshot(), Options::default(), &[], 0, 0.).unwrap();
    let c = l.clip;
    let click = |h: &mut Host, p: [f64; 2]| {
        workstation_bubble_step(h, json!({"pointer":p,"left":true}));
        workstation_bubble_step(h, json!({"pointer":p,"left":false}))
    };
    let s = click(&mut h, [c[0] + c[2] * 0.75, c[1] - 16.]);
    assert_eq!(s["viewports"]["page"], "properties");
    let s = click(&mut h, [c[0] + 20., c[1] + 45.]);
    assert_eq!(s["viewports"]["tracks"][0]["visible"], false);
    let s = click(&mut h, [c[0] + c[2] - 15., c[1] + c[3] * 0.62 + 15.]);
    assert_eq!(s["viewports"]["selected"], 1);
    assert!(
        s["viewports"]["tracks"]
            .as_array()
            .unwrap()
            .iter()
            .all(|t| t["visible"] == false)
    );
    let s = click(&mut h, [c[0] + 20., c[1] + 75.]);
    assert_eq!(s["viewports"]["tracks"][1]["visible"], true);
    let s = click(&mut h, [c[0] + 20., c[1] + c[3] * 0.62 + 45.]);
    assert_eq!(s["viewports"]["selected"], 0);
    assert_eq!(s["viewports"]["tracks"][0]["visible"], false);
    assert_eq!(s["viewports"]["tracks"][1]["visible"], true);
    assert_eq!(workstation_bubble_snapshot(&mut h), original);
    workstation_bubble_close(&mut h);
    workstation_bubble_remove_trace(h);
}

#[test]
fn workstation_mix_preview_registered_step_preserves_document_and_stays_hidden() {
    let mut h=traced_host();workstation_bubble_begin(&mut h);
    let original=workstation_bubble_snapshot(&mut h);
    let state=workstation_bubble_step(&mut h,Value::Null);
    let rows=state["viewports"]["tracks"].as_array().unwrap();
    assert!(rows.iter().any(|t|t["id"]==crate::workstation::mix_preview::ID&&t["visible"]==false));
    assert_eq!(workstation_bubble_snapshot(&mut h),original);
    let result=h.invoke("WorkstationDataSystem.MixPreview",json!({})).unwrap();
    assert_eq!(result["phase"],"empty");
    h.invoke("AudioWorkstationSystem.Close",Value::Null).unwrap();
}

#[test]
fn edge_hover_layers_over_manual_arrow_toggles() {
    let mut h = traced_host();
    workstation_bubble_begin(&mut h);
    h.audio_workstation.enable_edge_hover_fixture();
    let mut step = |point: [f64;2], arrow: bool| {
        let status = h.invoke("AudioWorkstationSystem.Step",json!({
            "dt":0.05,"aspect":1280./720.,"viewport":[1280.,720.],
            "framebuffer":[2560.,1440.],"canvas_scale":1.,
            "keys":[false,false,arrow,false,false],
            "editor":{"focused":true,"left":false,"right":false,"pointer":point}
        })).unwrap();
        status["panels"][2]["open"].as_bool().unwrap()
    };
    let center = [640.,360.];
    let outside = [-43.,360.];
    assert!(!step(center,true));
    for _ in 0..12 { assert!(!step(center,false)); }
    for _ in 0..6 { step(outside,false); }
    assert!(step(outside,false));
    for _ in 0..6 { step(center,false); }
    assert!(!step(center,false));
    for _ in 0..6 { step([2.,360.],false); }
    assert!(step(outside,true));
    for _ in 0..12 { assert!(step(center,false)); }
    assert!(!step(outside,true));
    for _ in 0..8 { assert!(!step(outside,false)); }
    workstation_bubble_close(&mut h);
    workstation_bubble_remove_trace(h);
}

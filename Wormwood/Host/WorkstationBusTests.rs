// Registered Host routes and the real Step controller, using the graphics test
// driver. This is control/geometry evidence, not native visual or device QA.
#[test]
fn workstation_output_bus_meter_selection_delete_and_io_are_registered() {
    let mut h = traced_host();
    workstation_bubble_begin(&mut h);
    crate::workstation::panel_pages::activate(1);
    let status = workstation_bubble_step(&mut h, Value::Null);
    let controls = status["mixer_panel"]["controls"].as_array().unwrap();
    let c = controls.iter().find(|c| c["id"] == r#"SelectBus("matrix-L")"#)
        .expect("matrix meter hit target");
    let r = &c["rect"];
    let p = [r[0].as_f64().unwrap() + 15., r[1].as_f64().unwrap() + 20.];
    assert!((0. ..1280.).contains(&p[0]));
    workstation_bubble_step(&mut h, json!({"pointer":p,"left":true}));
    let selected = workstation_bubble_step(&mut h, json!({"pointer":p,"left":false}));
    assert_eq!(selected["mixer_panel"]["selected_bus"], "matrix-L");
    let io = selected["track_io"]["controls"].as_array().unwrap();
    assert!(io.iter().any(|c| c["key"]=="rack_cell" && c["active"]==true &&
        c["track"]==json!(["matrix-L","rack_matrix_out","L","rack_sink"]).to_string()),"io={io:?}");
    let deleted = workstation_bubble_step(&mut h, json!({"pointer":p,"delete":true}));
    assert!(deleted["mixer_panel"]["selected_bus"].is_null());
    let doc = workstation_bubble_snapshot(&mut h);
    assert_eq!(doc["tracks"], json!([]));
    assert!(
        !doc["buses"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["id"] == "matrix-L")
    );
    h.invoke(
        "WorkstationDataSystem.Undo",
        json!({"document_revision":doc["revision"]}),
    )
    .unwrap();
    assert!(
        workstation_bubble_snapshot(&mut h)["buses"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["id"] == "matrix-L")
    );
    workstation_bubble_close(&mut h);
    workstation_bubble_remove_trace(h);
}
#[cfg(target_os = "macos")]
#[test]
fn workstation_output_bus_browser_creates_mix_and_accepts_stock_fx_only_on_mix() {
    use crate::workstation::{
        panel_layout::{Options, Viewport},
        panel_motion, plugin_browser,
    };
    let mut h = traced_host();
    workstation_bubble_begin(&mut h);
    let mut motion = panel_motion::State::default();
    motion.set_all_open(true);
    motion.advance(1.);
    let view = Viewport {
        width: 1280.,
        height: 720.,
        canvas_scale: 1.,
    };
    let layout =
        plugin_browser::layout(view, &motion.snapshot(), Options::default(), &[], 0, 0.).unwrap();
    let row = layout
        .rows
        .iter()
        .find(|r| r.item == Some(plugin_browser::Item::Component("mix")))
        .unwrap();
    let p = [row.rect[0] + 12., row.rect[1] + row.rect[3] * 0.5];
    let status = workstation_bubble_step(&mut h, Value::Null);
    let r = &status["mixer_panel"]["panel"];
    let dest = [r[0].as_f64().unwrap() + 160., r[1].as_f64().unwrap() + 50.];
    workstation_bubble_step(&mut h, json!({"pointer":p,"left":true}));
    workstation_bubble_step(&mut h, json!({"pointer":dest,"left":true}));
    workstation_bubble_step(&mut h, json!({"pointer":dest,"left":false}));
    let doc = workstation_bubble_snapshot(&mut h);
    assert_eq!(doc["tracks"], json!([]));
    assert_eq!(
        doc["buses"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|b| b["kind"] == "mix")
            .count(),
        1
    );
    let bus = doc["buses"].as_array().unwrap().last().unwrap()["id"].clone();
    assert_eq!(doc["buses"][4]["matrix_inputs"],json!([]));
    // A bus drop expands the mixer. Target its new edge after it settles.
    let settled=workstation_bubble_step(&mut h,Value::Null);
    let r=&settled["mixer_panel"]["panel"];
    let _reset=ResetPages(crate::workstation::panel_pages::config().active);
    struct ResetPages([usize;4]);
    impl Drop for ResetPages {
        fn drop(&mut self) {
            crate::workstation::panel_pages::restore_active(self.0);
            let _ = crate::workstation::panel_pages::save();
        }
    }
    // The first tab mounts the mixer, the second mounts inserts.
    let scale=view.ui_scale().min(1.2);
    let p = [r[0].as_f64().unwrap()+50.*scale, r[1].as_f64().unwrap()+15.*scale];
    workstation_bubble_step(&mut h, json!({"pointer":p,"left":true}));
    let page=workstation_bubble_step(&mut h, json!({"pointer":p,"left":false}));
    assert_eq!(page["bottom_panel"]["page"],1,"tab={p:?}");
    let r=&page["bottom_panel"]["panel"];
    let dest=[r[0].as_f64().unwrap()+160.,r[1].as_f64().unwrap()+70.];
    motion.set_expanded(crate::workstation::panel_motion::Edge::Bottom,true);
    motion.advance(1.);
    let catalog = h.workstation.with(|s| Ok(s.plugins.status())).unwrap()["catalog"]
        .as_array()
        .unwrap()
        .clone();
    let layout = plugin_browser::layout(
        view,
        &motion.snapshot(),
        Options::default(),
        &catalog,
        0,
        0.,
    )
    .unwrap();
    let row = layout
        .rows
        .iter()
        .find(|r| r.text == "U Shaping EQ")
        .unwrap();
    let mut from = [row.rect[0] + 8., row.rect[1] + row.rect[3] * 0.5];
    if from[1] >= layout.content[1]+layout.content[3] {
        let scroll = (layout.content[1]+layout.content[3]*0.5-from[1]).max(layout.minimum);
        let delta = scroll / (43.2*layout.scale);
        workstation_bubble_step(&mut h,json!({"pointer":[from[0],layout.content[1]+20.],"wheel":[0.,delta]}));
        from[1]+=scroll;
    }
    workstation_bubble_step(&mut h, json!({"pointer":from,"left":true}));
    workstation_bubble_step(&mut h, json!({"pointer":dest,"left":true}));
    let dropped = workstation_bubble_step(&mut h, json!({"pointer":dest,"left":false}));
    assert!(dropped["arrangement_error"].is_null(), "{}",dropped["arrangement_error"]);
    let status = h.workstation.with(|s| Ok(s.plugins.status())).unwrap();
    assert!(
        status["inserts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["track"] == bus), "src={from:?} dest={dest:?} error={} inserts={}",dropped["audio_library_error"],status["inserts"]
    );
    assert!(
        crate::base_system::layer_one::plugin_connection_system::dispatch(
            &mut h,
            "Command",
            &json!({"op":"add","track":"matrix-L","stock":"LShaping"})
        )
        .is_err()
    );
    workstation_bubble_close(&mut h);
    workstation_bubble_remove_trace(h);
}

#[test]
fn workstation_trackless_clip_channel_routing_uses_registered_hooks_and_undo(){
 let mut h=traced_host();
 let mut edit=|hook:&str,mut v:Value|{let snap=h.invoke("WorkstationDataSystem.Snapshot",Value::Null).unwrap();v["document_revision"]=snap["revision"].clone();h.invoke(hook,v).unwrap()};
 edit("WorkstationDataSystem.PutSource",json!({"id":"src","sample_rate":8000,"channels":2,"samples":[1.,2.,0.,0.]}));
 edit("WorkstationDataSystem.PutBus",json!({"id":"channel-1","kind":"channel","name":"Channel Bus 1","output":"matrix-L"}));
 edit("WorkstationDataSystem.PutClip",json!({"id":"free","kind":"audio","source":"src","start_seconds":0.,"source_offset_seconds":0.,"duration_seconds":2./8000.,"output":"channel-1"}));
 edit("WorkstationDataSystem.SetClipRouting",json!({"id":"free","output":"matrix-R"}));
 let pcm=edit("WorkstationDataSystem.RenderRange",json!({"sample_rate":8000,"start_frame":0,"frames":2}));assert_eq!(pcm["matrix_pcm"][0],json!([0.,0.,0.,3.]));
 edit("WorkstationDataSystem.Undo",json!({}));
 let pcm=edit("WorkstationDataSystem.RenderRange",json!({"sample_rate":8000,"start_frame":0,"frames":2}));assert_eq!(pcm["matrix_pcm"][0],json!([3.,0.,0.,0.]));
 let snapshot=h.invoke("WorkstationDataSystem.Snapshot",Value::Null).unwrap();assert_eq!(snapshot["tracks"],json!([]));
 assert_eq!(snapshot["buses"].as_array().unwrap().last().unwrap()["timeline"],false);
 drop(h.trace_writer.borrow_mut().take());fs::remove_file(&h.trace).unwrap();
}


#[test]
fn workstation_output_bus_grid_replaces_direct_with_mix_and_undo_restores() {
    let mut h = traced_host();
    workstation_bubble_begin(&mut h);
    h.invoke("WorkstationDataSystem.PutBus",json!({"document_revision":0,"kind":"mix","id":"cue","name":"Cue"})).unwrap();
    let click = |h:&mut Host, route:Value, active:bool| {
        let status=workstation_bubble_step(h, Value::Null);
        let controls=status["track_io"]["controls"].as_array().unwrap();
        let cell=controls.iter().find(|c| c["track"]==route.to_string()).unwrap_or_else(|| panic!("Missing {route}, page={} available={:?}",status["track_io"]["page"],controls.iter().map(|c|&c["text"]).collect::<Vec<_>>()));
        assert_eq!(cell["key"],"rack_cell");
        assert_eq!(cell["active"],active);
        let r=&cell["rect"];
        let p=[r[0].as_f64().unwrap()+r[2].as_f64().unwrap()/2.,r[1].as_f64().unwrap()+13.];
        assert!((0. ..1280.).contains(&p[0]) && (0. ..720.).contains(&p[1]));
        workstation_bubble_step(h,json!({"pointer":p,"left":true}));
        let result=workstation_bubble_step(h,json!({"pointer":p,"left":false}));
        assert!(result["track_io_error"].is_null(),"{}",result["track_io_error"]);
    };
    let route = json!(["matrix-L","rack_matrix_out","cue","rack_mix_in"]);
    click(&mut h,route.clone(),false);
    let snap=workstation_bubble_snapshot(&mut h);
    assert_eq!(snap["buses"][0]["output"],"cue");
    assert_eq!(snap["buses"][4]["matrix_inputs"],json!(["matrix-L"]));
    click(&mut h,route,true);
    let snap=workstation_bubble_snapshot(&mut h);
    assert_eq!(snap["buses"][0]["output"],"OFF");
    for expected in ["cue","flown_array"] {
        let revision=workstation_bubble_snapshot(&mut h)["revision"].clone();
        h.invoke("WorkstationDataSystem.Undo",json!({"document_revision":revision})).unwrap();
        assert_eq!(workstation_bubble_snapshot(&mut h)["buses"][0]["output"],expected);
    }
    workstation_bubble_close(&mut h);
    workstation_bubble_remove_trace(h);
}

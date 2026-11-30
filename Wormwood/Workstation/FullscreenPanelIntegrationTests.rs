// Exercise the registered application routes and actual optical packet.
#[test]
fn timeline_overview_overlay_stays_outside_panel_pixels() {
    let mut h=traced_host();h.backend="WebGPU".into();
    h.invoke("AudioWorkstationSystem.Begin",Value::Null).unwrap();
    for scale in [1.,0.8,0.61,1.] {
        for swapped in [false,true] {
            h.invoke("AudioWorkstationSystem.Step",json!({
                "dt":1.,"aspect":1280./720.,"viewport":[1280.,720.],"framebuffer":[1280.,720.],
                "canvas_scale":scale,"swap_sides":swapped,"swap_horizontal":swapped,
                "keys":[false,false,false,false,false]})).unwrap();
            let group=h.graphics.plugin_surface["groups"].as_array().unwrap().iter().find(|group|
                group["browser_faces"][0]["color"]==json!([8.,10.,14.])).expect("timeline overview group");
            let clip:[f64;4]=serde_json::from_value(group["clip"].clone()).unwrap();
            assert!(clip[2]>0. && clip[3]>0.);
            let rows=h.graphics.workstation_frame.as_ref().unwrap();let mpp=1.3/720.;
            for panel in 0..4 {
                let at=32+40*panel;let origin=rows[at+2];let half=rows[at+3];
                let left=640.+(origin[0]-half[0])as f64/mpp;
                let top=360.-(origin[1]+half[1])as f64/mpp;
                let right=640.+(origin[0]+half[0])as f64/mpp;
                let bottom=360.-(origin[1]-half[1])as f64/mpp;
                assert!(clip[0]+clip[2]<=left+0.01 || clip[0]>=right-0.01
                    || clip[1]+clip[3]<=top+0.01 || clip[1]>=bottom-0.01,
                    "overview overlay covers panel {panel} at scale {scale}");
            }
        }
    }
    workstation_bubble_close(&mut h);workstation_bubble_remove_trace(h);
}

#[test]
fn overview_scale_animates_the_registered_panel_packet_and_reverses_in_place() {
    let mut h=traced_host();h.backend="WebGPU".into();
    h.invoke("AudioWorkstationSystem.Begin",Value::Null).unwrap();
    let step=|h:&mut Host,scale:f64,dt:f64|h.invoke("AudioWorkstationSystem.Step",json!({
        "dt":dt,"aspect":1280./720.,"viewport":[1280.,720.],"framebuffer":[1280.,720.],
        "canvas_scale":scale,"keys":[false,false,false,false,false]})).unwrap();
    step(&mut h,1.,1.);
    let height=|h:&Host|h.graphics.workstation_frame.as_ref().unwrap()[35][1];
    let native=height(&h);
    step(&mut h,0.61,0.05);let first=height(&h);
    assert!(first<native && first>native*0.61,"first zoom frame must be intermediate");
    step(&mut h,0.61,0.05);let second=height(&h);
    assert!(second<first && second>native*0.61);
    step(&mut h,1.,0.05);let reversed=height(&h);
    assert!(reversed>second && reversed<native,"reverse from the current pose");
    step(&mut h,0.61,1.);
    assert!((height(&h)-native*0.61).abs()<1e-5);
    step(&mut h,1.,1.);assert_eq!(height(&h),native);
    workstation_bubble_close(&mut h);workstation_bubble_remove_trace(h);
}

#[test]
fn overview_arrows_hide_once_and_preserve_native_panel_states() {
    let mut h=traced_host();
    h.backend="WebGPU".into();
    h.invoke("AudioWorkstationSystem.Begin",Value::Null).unwrap();
    let step=|h:&mut Host,scale:f64,keys:[bool;5],swapped:bool| {
        let mut status=Value::Null;
        // Let the overview parking ease settle while holding the same key.
        for _ in 0..3 {status=h.invoke("AudioWorkstationSystem.Step",json!({
            "dt":1.,"aspect":1280./720.,"viewport":[1280.,720.],"framebuffer":[1280.,720.],
            "canvas_scale":scale,"keys":keys,"swap_sides":swapped,"swap_horizontal":swapped})).unwrap();}
        status
    };
    let bounds=|h:&Host,logical:usize| {
        let rows=h.graphics.workstation_frame.as_ref().unwrap();
        let origin=rows[34+40*logical];let half=rows[35+40*logical];
        let mpp=1.3/720.;
        let x=640.+origin[0] as f64/mpp;let y=360.-origin[1] as f64/mpp;
        [x-half[0] as f64/mpp,y-half[1] as f64/mpp,
         x+half[0] as f64/mpp,y+half[1] as f64/mpp]
    };
    for open in [false,true] {
        for edge in ["top","bottom","left","right"] {
            h.invoke("AudioWorkstationSystem.SetPanel",json!({"edge":edge,"open":open})).unwrap();
        }
        for swapped in [false,true] {
            let native=step(&mut h,1.,[false;5],swapped);
            step(&mut h,0.61,[false;5],swapped);
            for index in 0..4 {
                let logical=if swapped {[1,0,3,2][index]}else{index};
                let visible=bounds(&h,logical);
                let mut keys=[false;5];keys[index]=true;
                let hidden=step(&mut h,0.61,keys,swapped);
                assert_eq!(hidden["panels"],native["panels"],"overview arrow must preserve native panel state");
                let parked=bounds(&h,logical);
                assert!(match index {
                    0=>parked[3]<=0.01,1=>parked[1]>=720.-0.01,
                    2=>parked[2]<=0.01,_=>parked[0]>=1280.-0.01,
                },"first arrow must hide the complete panel at physical edge {index}: {parked:?}");
                step(&mut h,0.61,keys,swapped);
                assert_eq!(bounds(&h,logical),parked,"held arrow must not reveal it again");
                step(&mut h,0.61,[false;5],swapped);
                step(&mut h,0.61,keys,swapped);
                assert_eq!(bounds(&h,logical),visible,"second arrow restores the same overview pose");
                step(&mut h,0.61,[false;5],swapped);
            }
            let restored=step(&mut h,1.,[false;5],swapped);
            assert_eq!(restored["panels"],native["panels"]);
        }
    }
    workstation_bubble_close(&mut h);workstation_bubble_remove_trace(h);
}

#[test]
fn fullscreen_tests_registered_shortcuts_visibility_and_escape() {
    let mut h=traced_host();
    // Match the canonical desktop app; the default host backend is OpenGL.
    h.backend="WebGPU".into();
    h.invoke("AudioWorkstationSystem.Begin",Value::Null).unwrap();
    let step=|h:&mut Host,keys:[bool;5],expand:bool,editor:Value|h.invoke("AudioWorkstationSystem.Step",json!({
        "dt":1.,"aspect":1280./720.,"viewport":[1280.,720.],"framebuffer":[1280.,720.],
        "canvas_scale":1.,"keys":keys,"expand":expand,"editor":editor})).unwrap_or_else(|e|panic!("panel step keys={keys:?}, expand={expand}: {e}"));
    step(&mut h,[false;5],false,Value::Null);
    for (index,edge) in [(0,"top"),(2,"left"),(1,"bottom"),(3,"right")] {
        let mut keys=[false;5];keys[index]=true;
        let status=step(&mut h,keys,true,Value::Null);
        assert_eq!(status["panel_view"],"slim");
        // Holding the shortcut does not cycle repeatedly.
        assert_eq!(step(&mut h,keys,true,Value::Null)["panel_view"],"slim");
        step(&mut h,[false;5],false,Value::Null);
        assert_eq!(step(&mut h,keys,true,Value::Null)["panel_view"],"three-quarter");
        step(&mut h,[false;5],false,Value::Null);
        let status=step(&mut h,keys,true,Value::Null);
        assert_eq!(status["fullscreen_panel"],edge);
        assert_eq!(status["panel_view"],"fullscreen");
        let rows=h.graphics.workstation_frame.as_ref().unwrap();
        for i in 0..4 {assert_eq!(rows[32+40*i][0],if i==index{1.}else{0.});}
        let status=step(&mut h,[false;5],false,json!({"escape":true}));
        assert!(status["fullscreen_panel"].is_null());
        let rows=h.graphics.workstation_frame.as_ref().unwrap();
        assert!((0..4).all(|i|rows[32+40*i][0]==1.));
        step(&mut h,[false;5],false,Value::Null);
    }
    h.invoke("AudioWorkstationSystem.SetPanel",json!({"edge":"bottom","expanded":true})).unwrap();
    step(&mut h,[false;5],false,Value::Null);
    let status=step(&mut h,[false,true,false,false,false],false,Value::Null);
    assert_eq!(status["panels"][1]["expanded"],false);
    assert_eq!(status["panels"][1]["open"],true);
    assert_eq!(h.invoke("AudioWorkstationSystem.SetPanel",json!({"edge":"top","fullscreen":true})).unwrap()["panel_view"],"fullscreen");
    workstation_bubble_close(&mut h);workstation_bubble_remove_trace(h);
}

#[test]
fn workstation_normal_track_fader_registered_input_routes() {
    let mut h=traced_host();
    h.invoke("AudioWorkstationSystem.Begin",Value::Null).unwrap();
    let revision=h.invoke("WorkstationDataSystem.Snapshot",Value::Null).unwrap()["revision"].clone();
    h.invoke("WorkstationDataSystem.PutTrack",json!({"document_revision":revision,"id":"fader-check","name":"Fader check","kind":"audio"})).unwrap();
    let step=|h:&mut Host,editor:Value|h.invoke("AudioWorkstationSystem.Step",json!({"dt":1.,"aspect":1280./800.,"viewport":[1280.,800.],"framebuffer":[1280.,800.],"canvas_scale":1.,"keys":[false,false,false,false,false],"editor":editor})).unwrap();
    let status=step(&mut h,json!({"focused":true}));
    let knob=&status["bottom_panel"]["faders"][0]["knob"];
    let x=knob[0].as_f64().unwrap()+12.5;let y=knob[1].as_f64().unwrap()+12.5;
    let down=step(&mut h,json!({"pointer":[x,y],"left":true,"focused":true}));
    assert_eq!(down["arrangement"]["selected_track"],"fader-check","{}",down["bottom_panel"]);
    let moved=step(&mut h,json!({"pointer":[x,y+35.],"left":true,"focused":true}));
    assert_ne!(moved["bottom_panel"]["faders"][0]["normalized"],status["bottom_panel"]["faders"][0]["normalized"],"{}",moved["bottom_panel"]);
    step(&mut h,json!({"pointer":[x,y+35.],"left":false,"focused":true}));
    workstation_bubble_close(&mut h);workstation_bubble_remove_trace(h);
}

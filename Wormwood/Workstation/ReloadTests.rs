//! Standalone checks for the actual reload boundary, without graphics or audio.
#![allow(dead_code)]
#[path="PanelMotion.rs"] mod panel_motion;
// This isolated development harness exercises the desktop protocol.
const TOUCH_LAYOUT: bool = false;
#[path="PanelLayoutCore.rs"] mod panel_layout_core;
#[path="ReloadProtocol.rs"] mod reload_protocol;
#[path="UiReload.rs"] mod ui_reload;

#[test]
fn numeric_protocol_preserves_builtin_layout_and_preamp() {
    use panel_layout_core::*;
    use panel_motion::*;
    for scale in [0.25,0.61,1.] {for open in [false,true] {for swap in [false,true] {
        for preamp in [0.,0.5,1.] {for full in [false,true] {for slim in [0.,0.5,1.] {
            let view=Viewport{width:1280.,height:720.,canvas_scale:scale};
            let motion=Snapshot{extensions:[if open {1.}else{0.};4],open:[open;4],
                slim:[slim;4],preamp_split:preamp,fullscreen:if full {[1.,0.,0.,0.]}else{[0.;4]},..Snapshot::default()};
            let options=Options{swap_sides:swap,swap_horizontal:swap,..Options::default()};
            for split in [false,true] {
                let expected=if split {[preamp_rect(view,&motion,options).unwrap();4]}else{layout(view,&motion,options).unwrap()};
                let actual=reload_protocol::Request::new(view,&motion,options,split).evaluate().unwrap().checked(split).unwrap();
                assert_eq!(actual,expected);
            }
        }}}
    }}}
}

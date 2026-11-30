//! Projection/input adapter for the open air between the visible panel models.
//! This helper is owned by AudioWorkstationSystem; it never mutates the document
//! or invokes another System. All positions are logical pixels until projection.
use super::{panel_layout::{self, Options, Viewport}, panel_motion::Snapshot,
    piano_roll::{Editor, Input, Rect}};
use serde_json::{Value, json};

pub(crate) fn canvas(view: Viewport, motion: &Snapshot, options: Options) -> Result<Rect, String> {
    if !motion.timeline_visible() && motion.mobile_page.is_none() {return Ok(Rect{left:0.,top:0.,width:0.,height:0.});}
    if let Some(page)=motion.mobile_page {
        return Ok(if page==super::panel_motion::MobilePage::Timeline {
            Rect{left:8.,top:8.,width:(view.width-16.).max(0.),height:(view.height-16.).max(0.)}
        } else {Rect{left:0.,top:0.,width:0.,height:0.}});
    }
    let panels = panel_layout::visual_bounds(view, motion, options)?;
    Ok(canvas_from_bounds(view, panels, options))
}

/// Unfitted desktop timelines keep their horizontal extent and lower boundary.
/// Their header follows the physical top panel at every scale, just as the
/// fitted header does; native-scale headers must not remain behind that panel.
/// Mobile pages and fullscreen workspaces keep their existing visibility rules.
pub(crate) fn timeline_canvas(view: Viewport, motion: &Snapshot, options: Options, unfitted: bool, render: bool) -> Result<Rect, String> {
    if unfitted && motion.mobile_page.is_none() && motion.timeline_visible() {
        let width = view.width * view.canvas_scale;
        let height = view.height * view.canvas_scale;
        let bottom=(view.height-height)*0.5+8.+(height-16.).max(0.);
        let panels=panel_layout::visual_bounds(view,motion,options)?;
        let panel=panels[if options.swap_horizontal {1}else{0}];
        let top=(panel.y+panel.height).clamp(0.,view.height)+8.;
        return Ok(Rect { left:(view.width-width)*0.5, top,
            width, height:(bottom-top).max(0.) });
    }
    let mut rect=if render { render_canvas(view,motion,options)? } else { canvas(view,motion,options)? };
    // The timeline uses the complete opening, without piano-room side padding.
    if motion.mobile_page.is_none() && rect.width>0. {
        rect.left-=8.;
        rect.width+=16.;
    }
    Ok(rect)
}

/// Keep the timeline projection fixed while its mobile cover slides. Input
/// continues using `canvas`, which stays empty for every active panel page.
pub(crate) fn render_canvas(view: Viewport, motion: &Snapshot, options: Options) -> Result<Rect, String> {
    if matches!(motion.mobile_page, Some(super::panel_motion::MobilePage::Panel(_))) && motion.mobile_progress < 1. {
        return Ok(Rect{left:8.,top:8.,width:(view.width-16.).max(0.),height:(view.height-16.).max(0.)});
    }
    canvas(view,motion,options)
}

pub(super) fn canvas_from_bounds(view: Viewport, panels: [panel_layout::Rect;4], options: Options) -> Rect {
    let (top, bottom) = if options.swap_horizontal {(1,0)} else {(0,1)};
    let (left, right) = if options.swap_sides {(3,2)} else {(2,3)};
    let x = (panels[left].x + panels[left].width).max(0.).min(view.width);
    let end = panels[right].x.max(0.).min(view.width);
    let y = (panels[top].y + panels[top].height).max(0.).min(view.height);
    let lower = panels[bottom].y.max(0.).min(view.height);
    // A fully expanded panel can cover the editor. Keep a finite transform but
    // return a zero-area hit region instead of drawing through a panel.
    Rect {left:x+8.,top:y+8.,width:(end-x-16.).max(0.),height:(lower-y-16.).max(0.)}
}
pub(crate) fn contains(rect: Rect, p: [f64;2]) -> bool {
    rect.width>1. && rect.height>1. && p[0]>=rect.left && p[0]<rect.left+rect.width
        && p[1]>=rect.top && p[1]<rect.top+rect.height
}
pub(crate) fn input(value: &Value) -> Input {
    let pointer = value["pointer"].as_array().filter(|a|a.len()==2).and_then(|a| {
        let p=[a[0].as_f64()?,a[1].as_f64()?];
        p.iter().all(|x|x.is_finite()).then_some(p)
    });
    let wheel = serde_json::from_value::<[f64;2]>(value["wheel"].clone()).ok()
        .filter(|v|v.iter().all(|x|x.is_finite())).unwrap_or([0.;2]);
    Input {pointer,left:value["left"]==true,right:value["right"]==true,
        shift:value["shift"]==true,alt:value["alt"]==true,command:value["command"]==true,
        wheel,remapped_edit:value["remapped_edit"]==true,delete:value["delete"]==true,escape:value["escape"]==true,
        draw:value["draw"]==true,paint:value["paint"]==true,snap_toggle:value["snap_toggle"]==true,
        tab:value["tab"]==true,enter:value["enter"]==true,home:value["home"]==true,
        key_events:value["key_events"]==true,enter_pressed:value["enter_pressed"]==true,
        deselect_pressed:value["deselect_pressed"]==true,
        split_clip_pressed:value["split_clip_pressed"]==true,
        create_range_pressed:value["create_range_pressed"]==true,
        loop_range_pressed:value["loop_range_pressed"]==true,
        enter_modifiers:value["enter_modifiers"].as_u64().unwrap_or(0).min(255) as u8,
        undo:value["undo"]==true,redo:value["redo"]==true,
        arrows:std::array::from_fn(|i|value["arrows"][i]==true),..Input::default()}
}
pub(crate) fn presentation(editor: &Editor, rect: Rect, view: Viewport) -> Value {
    if !editor.is_open() || rect.width<=1. || rect.height<=1. {return Value::Null;}
    let clock=editor.viewport();
    let mpp=1.3/view.height;
    let height=(rect.height/clock.key_span())*super::piano_key_layout::WHITE_HEIGHT*mpp;
    let world=|p:[f64;2]|[(p[0]-view.width*0.5)*mpp,(view.height*0.5-p[1])*mpp];
    let lo=world([rect.left,rect.top+rect.height]);
    let hi=world([rect.left+rect.width,rect.top]);
    let edo=editor.status()["edo"].as_f64().unwrap_or(12.);
    let notes:Vec<Value>=editor.notes().into_iter().filter_map(|note| {
        let note_height=clock.note_height(note.pitch,rect)*mpp;
        let p=clock.project(note.quarter,note.pitch as f64,rect);
        let mut end=clock.project(note.quarter+note.length_quarters,note.pitch as f64,rect);
        if editor.is_cc() { end[0]=end[0].max(p[0]+10.); }
        let end_y=clock.project(note.quarter,note.pitch as f64+note.bend*edo/12.,rect)[1];
        let bend_y=(p[1]-end_y)*mpp;
        // Cull whole models only. Duration remains exact at the viewport edges;
        // the native triangle query clips the shared open-air editing volume.
        if end[0]<rect.left || p[0]>rect.left+rect.width
            || p[1].max(end_y)+height/mpp<rect.top || p[1].min(end_y)-height/mpp>rect.top+rect.height {return None;}
        let w=world(p);
        // Window geometry only beyond the visible field plus two note heights.
        // This keeps extreme pan/zoom numerically local; every visible onset
        // and end retains its exact projected position and source timing.
        let x=w[0].max(lo[0]-2.*height);
        let original_end=world(end)[0];
        let end_x=original_end.min(hi[0]+2.*height);
        let full=(original_end-w[0]).max(1e-12);
        let u=((x-w[0])/full).clamp(0.,1.);let d=((end_x-x)/full).clamp(0.,1.);
        let bend_curve=[bend_y*u*u*(3.-2.*u),bend_y*6.*u*(1.-u)*d,
            bend_y*(3.-6.*u)*d*d,-2.*bend_y*d*d*d];
        Some(json!({"id":note.id,"x":x,"y":w[1],"length":(end_x-x).max(1e-12),
            "bend_curve":bend_curve,"height_m":note_height,"age":note.placement_age,"selected":note.selected,"pitch":note.pitch}))
    }).collect();
    json!({"height_m":height,"notes":notes,"clip_rect":[lo[0],lo[1],hi[0],hi[1]]})
}

#[cfg(test)] mod mobile_canvas_tests {
    use super::*;use super::super::panel_motion::{MobilePage,Edge};
    #[test] fn unfitted_timeline_keeps_width_and_bottom_while_header_follows_panel() {
        let view=Viewport{width:1000.,height:600.,canvas_scale:1.};
        let mut state=super::super::panel_motion::State::default();
        let before=timeline_canvas(view,&state.snapshot(),Options::default(),true,false).unwrap();
        state.set_all_open(true); state.advance(1.);
        let after=timeline_canvas(view,&state.snapshot(),Options::default(),true,true).unwrap();
        assert_eq!([before.left,before.top,before.width,before.height],[0.,8.,1000.,584.]);
        assert_eq!([before.left,before.width,before.top+before.height],[after.left,after.width,after.top+after.height]);
        let panel=panel_layout::visual_bounds(view,&state.snapshot(),Options::default()).unwrap()[0];
        assert_eq!(after.top,panel.y+panel.height+8.);
        assert!(after.top>before.top);
        let fitted=timeline_canvas(view,&state.snapshot(),Options::default(),false,false).unwrap();
        assert!(fitted.width<after.width && fitted.height<after.height);
    }
    #[test] fn mobile_timeline_uses_fullscreen_and_panel_pages_hide_editor_hits() {
        let view=Viewport{width:390.,height:844.,canvas_scale:1.};
        let mut motion=Snapshot{mobile_page:Some(MobilePage::Timeline),..Snapshot::default()};
        let r=canvas(view,&motion,Options::default()).unwrap();assert_eq!([r.left,r.top,r.width,r.height],[8.,8.,374.,828.]);
        for edge in Edge::ALL {motion.mobile_page=Some(MobilePage::Panel(edge));let r=canvas(view,&motion,Options::default()).unwrap();assert_eq!([r.width,r.height],[0.,0.]);assert!(!contains(r,[195.,422.]));}
    }
}

#[cfg(test)] mod desktop_overview_tests {
    use super::*;
    use super::super::{arrangement::Arrangement, panel_motion::{Edge, State}, timeline_bar_scene};

    fn close(actual: f64, expected: f64) {
        assert!((actual-expected).abs()<1e-4, "{actual} != {expected}");
    }
    fn rect_values(rect: Rect) -> [f64;4] {
        [rect.left,rect.top,rect.width,rect.height]
    }
    fn bar(packet: &Value, name: &str) -> [f64;4] {
        serde_json::from_value(packet["timeline_bars"][name].clone()).unwrap()
    }
    fn opened() -> Snapshot {
        let mut motion=State::default();
        motion.set_animations_enabled(false);
        motion.set_all_open(true);
        // Unequal horizontal depths make a top/bottom swap observable.
        motion.set_expanded(Edge::Bottom,true);
        motion.advance(0.);
        motion.snapshot()
    }
    fn arrangement() -> Arrangement {
        let mut arrangement=Arrangement::default();
        arrangement.sync(&json!({"revision":1,"tracks":[],"clips":[]})).unwrap();
        arrangement
    }

    #[test]
    fn overview_bars_follow_the_current_canvas_and_restore_manual_placement() {
        let motion=opened();
        for (width,height) in [(1280.,720.),(1600.,900.)] {
            for swap_horizontal in [false,true] {
                for unfitted in [false,true] {
                    for offset in [0.,12.] {
                        let options=Options{swap_horizontal,..Options::default()};
                        let mut arrangement=arrangement();
                        let full=Viewport{width,height,canvas_scale:1.};
                        let initial=timeline_canvas(full,&motion,options,unfitted,false).unwrap();
                        if offset>0. {
                            let zoom=bar(&arrangement.presentation(initial,None,Value::Null),"zoom");
                            let pointer=[zoom[0]+zoom[2]*0.5,zoom[1]+20.];
                            arrangement.update(&Input{pointer:Some(pointer),left:true,shift:true,..Input::default()},initial);
                            arrangement.update(&Input{pointer:Some([pointer[0],pointer[1]+offset]),left:true,shift:true,..Input::default()},initial);
                            arrangement.update(&Input::default(),initial);
                        }
                        let mut first=None;
                        let mut previous=None;
                        for scale in [1.,0.999,0.9,0.8,0.7,0.61,0.7,0.8,0.9,0.999,1.] {
                            let view=Viewport{width,height,canvas_scale:scale};
                            let input=timeline_canvas(view,&motion,options,unfitted,false).unwrap();
                            let render=timeline_canvas(view,&motion,options,unfitted,true).unwrap();
                            assert_eq!(rect_values(input),rect_values(render));
                            let packet=arrangement.presentation(render,None,Value::Null);
                            let zoom=bar(&packet,"zoom");
                            let loop_face=bar(&packet,"loop");
                            let panel=panel_layout::visual_bounds(view,&motion,options).unwrap()[if swap_horizontal {1}else{0}];
                            let edge=(panel.y+panel.height).clamp(0.,view.height);
                            close(zoom[1],input.top+offset);
                            close(zoom[1],edge+8.+offset);
                            if let Some((old_zoom,old_edge))=previous {close(zoom[1]-old_zoom,edge-old_edge);}
                            previous=Some((zoom[1],edge));
                            close(loop_face[1]-zoom[1],36.);
                            assert!(loop_face[1]+loop_face[3]<=input.top+input.height);
                            if scale==0.61 {
                                let top=height*scale*0.3*if swap_horizontal {1.5}else{1.}+8.;
                                close(zoom[1],top+offset);
                            } else if scale==1. {
                                if let Some(first)=first {assert_eq!(zoom,first);}else {first=Some(zoom);}
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn overview_bar_rendering_and_hits_use_the_same_current_geometry() {
        let motion=opened();
        for swap_horizontal in [false,true] {
            for unfitted in [false,true] {
                let options=Options{swap_horizontal,..Options::default()};
                let mut arrangement=arrangement();
                arrangement.set_playhead(Some(8.));
                for scale in [1.,0.999,0.9,0.8,0.7,0.61,0.7,0.8,0.9,0.999,1.] {
                    let view=Viewport{width:1280.,height:720.,canvas_scale:scale};
                    let canvas=timeline_canvas(view,&motion,options,unfitted,false).unwrap();
                    arrangement.update(&Input::default(),canvas);
                    let packet=arrangement.presentation(canvas,None,Value::Null);
                    let zoom=bar(&packet,"zoom");
                    let loop_face=bar(&packet,"loop");
                    let playhead=bar(&packet,"playhead_handle");
                    close(playhead[1],canvas.top+super::super::timeline_bars::HEADER_HEIGHT-20.);
                    assert!(arrangement.wants_bar_shift(Some([zoom[0]+zoom[2]*0.5,zoom[1]+20.])));
                    assert!(!arrangement.wants_bar_shift(Some([zoom[0]+zoom[2]*0.5,loop_face[1]+6.])));
                    arrangement.update(&Input{pointer:Some([loop_face[0]+loop_face[2]*0.5,loop_face[1]+6.]),left:true,..Input::default()},canvas);
                    assert!(arrangement.consumes_pointer());
                    arrangement.update(&Input::default(),canvas);

                    let mut rows=vec![[0.;4];timeline_bar_scene::BASE+timeline_bar_scene::ROWS];
                    rows[35]=[0.2,0.05,0.,0.];
                    timeline_bar_scene::append(&mut rows,view,&motion,options,&packet,&Value::Null).unwrap();
                    let rendered=rows[timeline_bar_scene::BASE+1];
                    let mpp=1.3/view.height;
                    close(rendered[0] as f64/mpp+view.width*0.5,loop_face[0]+loop_face[2]*0.5);
                    close(view.height*0.5-rendered[1] as f64/mpp,loop_face[1]+loop_face[3]*0.5);
                    let rendered_playhead=rows[timeline_bar_scene::BASE+7];
                    close(view.height*0.5-rendered_playhead[1] as f64/mpp,playhead[1]+playhead[3]*0.5);
                }
            }
        }
    }

    #[test]
    fn unfitted_overview_header_follows_visible_and_parked_top_panels_continuously() {
        for swap_horizontal in [false,true] {
            let options=Options{swap_horizontal,..Options::default()};
            let top_index=if swap_horizontal {1}else{0};
            for native_open in [false,true] {
                for hidden in [0.,0.4,1.] {
                    let mut motion=opened();
                    motion.open[top_index]=native_open;
                    motion.extensions[top_index]=if native_open {1.}else{0.};
                    motion.overview_hide[top_index]=hidden;
                    let view=Viewport{width:1280.,height:720.,canvas_scale:0.61};
                    let panel=panel_layout::visual_bounds(view,&motion,options).unwrap()[top_index];
                    let canvas=timeline_canvas(view,&motion,options,true,false).unwrap();
                    close(canvas.top,(panel.y+panel.height).clamp(0.,view.height)+8.);
                    close(canvas.top+canvas.height,(view.height+view.height*view.canvas_scale)*0.5-8.);
                    close(canvas.left,(view.width-view.width*view.canvas_scale)*0.5);
                    close(canvas.width,view.width*view.canvas_scale);
                }
                let mut motion=opened();
                motion.open[top_index]=native_open;
                motion.extensions[top_index]=if native_open {1.}else{0.};
                let mut previous=None;
                for scale in [1.,0.999,0.9,0.8,0.7,0.61] {
                    let view=Viewport{width:1280.,height:720.,canvas_scale:scale};
                    let next=Viewport{canvas_scale:scale-0.000001,..view};
                    let a=timeline_canvas(view,&motion,options,true,false).unwrap();
                    let b=timeline_canvas(next,&motion,options,true,true).unwrap();
                    let panel=panel_layout::visual_bounds(view,&motion,options).unwrap()[top_index];
                    let edge=(panel.y+panel.height).clamp(0.,view.height);
                    close(a.top,edge+8.);
                    if let Some((old_top,old_edge))=previous {close(a.top-old_top,edge-old_edge);}
                    previous=Some((a.top,edge));
                    assert!((a.top-b.top).abs()<0.01,"header jumped at scale {scale}");
                    if scale==1. {assert_eq!([a.left,a.width,a.top+a.height],[0.,1280.,712.]);}
                }
            }
        }
    }
}

/// The native bounded queue preserves complete clicks when a slow game/camera
/// frame spans both button callbacks. Reject the whole malformed batch.
pub(crate) fn pointer_edges(value:&Value)->Result<Vec<([f64;2],bool)>,String>{
    if value.is_null(){return Ok(Vec::new());}
    let events=value.as_array().filter(|v|v.len()<=16).ok_or("invalid piano pointer event batch")?;
    events.iter().map(|e|{let p=serde_json::from_value::<[f64;2]>(e["pointer"].clone()).map_err(|_|"invalid piano pointer coordinates")?;
        if !p.iter().all(|x|x.is_finite()){return Err("invalid piano pointer coordinates".into());}
        Ok((p,e["left"].as_bool().ok_or("invalid piano pointer button")?))}).collect()
}

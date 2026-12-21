//! Existing right-panel ORIGAMI placeholder, wired to Cardinal's exact cycle.
//! Reference: DawTransportSystem::UpdateDawTransport / DawOrigamiPanels toggle;
//! DawUiSystem::updateOrigamiPanelButtonVisuals supplies the status text.
use super::{panel_layout::{self,Options,Rect,Viewport},panel_motion::Snapshot};
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub(crate) enum Mode {Off,On,#[default]FixedTop}
impl Mode {
 pub fn next(self)->Self{match self{Self::Off=>Self::On,Self::On=>Self::FixedTop,Self::FixedTop=>Self::Off}}
 pub fn caption(self)->&'static str{match self{Self::Off=>"ORIGAMI: OFF",Self::On=>"ORIGAMI: ON",Self::FixedTop=>"ORIGAMI: FIXED TOP"}}
 pub fn options(self,swap_sides:bool,swap_horizontal:bool)->Options{
  Options{origami:self!=Self::Off,fixed_top:self==Self::FixedTop,swap_sides,swap_horizontal,..Options::default()}
 }
}
#[derive(Default)]
pub(crate) struct Control {pub mode:Mode,pub changed_once:bool,captured:bool,previous_down:bool,pending:bool}
impl Control {
 pub fn owns_pointer(&self)->bool{self.captured}
 pub fn cancel(&mut self){self.captured=false;self.previous_down=false;self.pending=false;}
 pub fn update(&mut self,down:bool,inside:bool,blocked:bool)->bool{
  let activate=self.pending&&!blocked;self.pending=false;
  if activate{self.mode=self.mode.next();self.changed_once=true;}
  if blocked{self.captured=false;}else{
   if down&&!self.previous_down{self.captured=inside;}
   if !down&&self.previous_down{self.pending=self.captured&&inside;self.captured=false;}
  }
  self.previous_down=down;activate
 }
}
#[cfg(test)]mod tests{
 use super::*;use crate::workstation::panel_motion::{State,Edge};
pub(crate) fn target(view:Viewport,motion:&Snapshot,options:Options)->Option<Rect>{
 target_for(view,motion,options,"ORIGAMI")
}
pub(crate) fn target_for(view:Viewport,motion:&Snapshot,options:Options,text:&str)->Option<Rect>{
 let panel=if crate::workstation::panel_pages::enabled(){crate::workstation::panel_pages::rect(9,view,motion,options).ok()?}else{panel_layout::visual_bounds(view,motion,options).ok()?[3]};
 // Test the actual drawn control. On narrow panels Origami can start
 // below the viewport, so scroll the options page as a player would.
 use crate::workstation::{keyboard_toggle,track_io};
 use serde_json::json;
 let mut keyboard=keyboard_toggle::Ui::default();
 keyboard.ui_scale=view.ui_scale();
 let mut io=track_io::Ui::default();
 io.page=1;
 let doc=json!({"tracks":[],"revision":0});
 for _ in 0..64 {
     io.refresh(&doc,view,motion,options,0,false,0.).unwrap();
     let packet=io.presentation();
     if let Some(control)=packet["controls"].as_array()?.iter().find(|c|c["key"]==text.to_ascii_lowercase()){
         let [x,y,width,height]:[f64;4]=serde_json::from_value(control["rect"].clone()).unwrap();
         return Some(Rect{x,y,width,height});
     }
     let prev=keyboard.scroll;
     keyboard.update(&json!({"pointer":panel.center(),"wheel":[0.,-1.]}),panel,&mut io.page,false,false,0.);
     if keyboard.scroll==prev {break;}
     io.options_scroll=keyboard.scroll/view.ui_scale();
 }
 None
}
pub(crate) fn hit(view:Viewport,motion:&Snapshot,options:Options,p:[f64;2])->bool{
 hit_for(view,motion,options,p,"ORIGAMI")
}
pub(crate) fn hit_for(view:Viewport,motion:&Snapshot,options:Options,p:[f64;2],text:&str)->bool{
 if !p.iter().all(|x|x.is_finite())||p[0]<0.||p[1]<0.||p[0]>=view.width||p[1]>=view.height{return false;}
 if let Ok(Some(style))=crate::workstation::user_style::selected(){if style.surface(3,view,motion,options).ok().flatten().is_some() && !style.hit_panel_point(3,view,motion,options,p).unwrap_or(false){return false;}}
 target_for(view,motion,options,text).is_some_and(|r|p[0]>=r.x&&p[0]<r.x+r.width&&p[1]>=r.y&&p[1]<r.y+r.height)
}
 #[test]fn exact_cardinal_cycle_preserves_approved_initial_mode(){assert_eq!(Mode::default(),Mode::FixedTop);let mut m=Mode::Off;for next in [Mode::On,Mode::FixedTop,Mode::Off]{m=m.next();assert_eq!(m,next);}assert!(!Mode::Off.options(false,false).origami);assert!(!Mode::On.options(false,false).fixed_top);assert!(Mode::FixedTop.options(false,false).fixed_top);}
 #[test]fn release_inside_cycles_once_and_held_press_does_not_repeat(){let mut c=Control::default();assert!(!c.update(true,true,false));for _ in 0..10{assert!(!c.update(true,true,false));}assert!(!c.update(false,true,false));assert!(c.update(false,true,false));assert_eq!(c.mode,Mode::Off);assert!(!c.update(false,true,false));}
 #[test]fn cancelled_release_and_unrelated_drag_do_not_cycle(){for (start,end) in [(true,false),(false,true)]{let mut c=Control::default();c.update(true,start,false);c.update(false,end,false);assert!(!c.update(false,end,false));assert_eq!(c.mode,Mode::FixedTop);}}
 #[test]fn focus_loss_or_owned_gesture_cancels_pending_action(){let mut c=Control::default();c.update(true,true,false);c.update(false,true,false);assert!(!c.update(false,true,true));assert_eq!(c.mode,Mode::FixedTop);c.update(true,true,false);c.cancel();assert!(!c.update(false,true,false));}
 // Opening the physical panel alone still leaves the routing page active.
 // A hidden options page is deliberately placed outside the viewport.
 struct OptionsPage([usize;4]);
 impl OptionsPage {
     fn show()->Self {
         let old=Self(crate::workstation::panel_pages::config().active);
         crate::workstation::panel_pages::activate(9);
         old
     }
 }
 impl Drop for OptionsPage {
     fn drop(&mut self){crate::workstation::panel_pages::restore_active(self.0);}
 }
 #[test]fn hit_target_follows_all_three_modes_overview_and_panel_swaps(){let _page=OptionsPage::show();let mut m=State::default();m.set_all_open(true);m.advance(1.);for mode in [Mode::Off,Mode::On,Mode::FixedTop]{for scale in [0.5,1.]{for swap in [false,true]{let v=Viewport{width:960.,height:600.,canvas_scale:scale};let opts=mode.options(swap,false);let t=target(v,&m.snapshot(),opts).unwrap();assert!(hit(v,&m.snapshot(),opts,t.center()),"{mode:?} {scale} {swap} {t:?}");assert!(!hit(v,&m.snapshot(),opts,[t.x,t.y-t.height*2.]));}}}}
 #[test]fn hidden_and_nonfinite_targets_do_not_activate(){let _page=OptionsPage::show();let mut m=State::default();m.set_all_open(true);m.advance(1.);let v=Viewport{width:960.,height:600.,canvas_scale:1.};let opts=Mode::default().options(false,false);let p=target(v,&m.snapshot(),opts).unwrap().center();m.set_open(Edge::Right,false);m.advance(1.);assert!(!hit(v,&m.snapshot(),opts,p));for p in [[-1.,0.],[f64::NAN,0.],[960.,600.]]{assert!(!hit(v,&m.snapshot(),opts,p));}}

}

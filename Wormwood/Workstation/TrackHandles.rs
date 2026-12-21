//! Fixed display-space handle sizes and a separately persisted user preference.
use std::sync::{OnceLock,atomic::{AtomicBool,Ordering}};
use serde_json::{json,Value};
static CURRENT:AtomicBool=AtomicBool::new(false);
static SAVED:AtomicBool=AtomicBool::new(false);
static LOADED:OnceLock<()>=OnceLock::new();
fn path()->Option<std::path::PathBuf>{super::settings::preferences_path()?.parent().map(|p|p.join("track-handles.json"))}
pub(crate) fn square()->bool{LOADED.get_or_init(||{let enabled=path().and_then(|p|std::fs::read(p).ok()).and_then(|b|serde_json::from_slice::<Value>(&b).ok()).is_some_and(|v|v["square"]==true);CURRENT.store(enabled,Ordering::Relaxed);SAVED.store(enabled,Ordering::Relaxed);});CURRENT.load(Ordering::Relaxed)}
pub(crate) fn preview(enabled:bool){let _=square();CURRENT.store(enabled,Ordering::Relaxed);}
pub(crate) fn restore(){let _=square();CURRENT.store(SAVED.load(Ordering::Relaxed),Ordering::Relaxed);}
pub(crate) fn save()->Result<(),String>{let enabled=square();let path=path().ok_or("Settings location unavailable")?;std::fs::create_dir_all(path.parent().ok_or("Missing settings directory")?).map_err(|e|e.to_string())?;let temp=path.with_extension("tmp");std::fs::write(&temp,serde_json::to_vec_pretty(&json!({"square":enabled})).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;std::fs::rename(temp,path).map_err(|e|e.to_string())?;SAVED.store(enabled,Ordering::Relaxed);Ok(())}
/// Three quarters of each lane family's original, unzoomed default height.
/// Never read resized/display height here: square handles must stay fixed.
pub(crate) fn side(track:&Value)->f64{if matches!(track["kind"].as_str(),Some("audio"|"cc3d")){72.}else{48.}}
/// Empty display-space margin before every lane handle.
pub(crate) const LEFT_INSET:f64=20.;
#[derive(Clone,Copy,Debug)]
pub(crate) struct Face {pub left:f64,pub top:f64,pub width:f64,pub height:f64,pick_padding:f64}
impl Face {
    pub(crate) fn contains(self,point:[f64;2])->bool {
        point[0]>=self.left && point[0]<self.left+self.width+self.pick_padding
            && point[1]>=self.top && point[1]<self.top+self.height
    }
}
fn layout(track:&Value,lane_height:f64,is_square:bool)->Face {
    // Ordinary lane zoom keeps handles fixed. Shift scales the entire canvas.
    let side=side(track)*track["overview_scale"].as_f64().unwrap_or(1.);
    Face{left:LEFT_INSET,top:if is_square{(lane_height-side)*0.5}else{0.},
        width:if is_square{side}else{super::arrangement::HANDLE_FACE_WIDTH},
        height:if is_square{side}else{lane_height},pick_padding:if is_square{3.}else{6.}}
}
pub(crate) fn face(track:&Value,lane_height:f64)->Face{layout(track,lane_height,square())}
pub(crate) fn gutter()->f64{LEFT_INSET+if square(){72.}else{super::arrangement::HANDLE_FACE_WIDTH}}

#[cfg(test)] mod geometry_tests {
    use super::*;
    #[test] fn shifted_faces_keep_fixed_sizes_and_exclude_the_left_margin(){
        for (kind,side) in [("audio",72.),("cc3d",72.),("midi",48.),("cc",48.)] {
            let track=json!({"kind":kind});
            for height in [96.,192.] {
                for is_square in [false,true] {
                    let f=layout(&track,height,is_square);
                    assert_eq!(f.left,20.);
                    assert_eq!(f.width,if is_square{side}else{13.});
                    assert_eq!(f.height,if is_square{side}else{height});
                    assert_eq!(f.top+f.height*0.5,height*0.5);
                    assert!(f.contains([f.left+f.width*0.5,height*0.5]));
                    assert!(!f.contains([19.999,height*0.5]));
                    assert!(!f.contains([f.left+f.width+f.pick_padding,height*0.5]));
                }
            }
        }
    }
}

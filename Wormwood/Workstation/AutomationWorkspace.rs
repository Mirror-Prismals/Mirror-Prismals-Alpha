//! Dedicated continuous CC curve presentation. The keyboard is a pitch reference;
//! control values remain normalized automation, never audible MIDI notes.
use super::piano_roll::{Editor,Rect};
use serde_json::{Value,json};
pub(crate) fn curve(editor:&Editor,field:Rect)->Value {
 let clock=editor.viewport();let mut notes=editor.automation_points();notes.sort_by(|a,b|a[0].total_cmp(&b[0]));
 json!(notes.into_iter().map(|n|{
  let p=clock.project(n[0],n[1]*127.,field);
  [p[0],p[1]]
 }).collect::<Vec<_>>())
}

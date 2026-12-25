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

pub(crate) fn ribbon(points:&[[f64;2]],handles:&[[f64;2]],clip:[f64;4])->Value{
    let bands=super::cc_comp::COLORS.iter().enumerate()
        .map(|(i,color)|json!({"dy":(i as f64-3.)*1.5,"color":color})).collect::<Vec<_>>();
    json!({"kind":"cc","bands":bands,"line_width":1.5,"clip":clip,
        "points":points,"curves":super::cc_comp::display_curves(points),"handles":handles})
}

pub(crate) fn overlay(editor:&Editor,rect:Rect)->Value{
    let Some(duration)=editor.automation_duration() else{return Value::Null;};
    let field=super::piano_workspace::field(rect);
    if field.width<=0. || field.height<=0. {return Value::Null;}
    let clock=editor.viewport();
    let mut notes=editor.automation_points();
    notes.sort_by(|a,b|a[0].total_cmp(&b[0]));
    let first=notes.first().map_or(0.5,|p|p[1]);
    let last=notes.last().map_or(0.5,|p|p[1]);
    let project=|t,v:f64|clock.project(t,v*127.,field).map(|x|x.clamp(-32768.,32768.));
    let mut points=Vec::with_capacity(notes.len()+2);
    points.push(project(0.,first));
    points.extend(notes.iter().map(|p|project(p[0],p[1])));
    points.push(project(duration,last));
    let clip=[field.left,field.top,field.width,field.height];
    json!({"clip":clip,"fades":[ribbon(&points,&points[1..points.len()-1],clip)]})
}

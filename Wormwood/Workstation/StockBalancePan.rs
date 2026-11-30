//! Shared stock surface for stereo balance and true channel-moving pan.
use serde_json::{json,Value};
pub(crate) fn command(id:u64,rect:[f64;4],scale:f64,point:[f64;2])->Value {
    let plot=super::stock_eq::Controls::new(rect,scale).plot;
    let position=(2.*(point[0]-plot[0])/plot[2]-1.).clamp(-1.,1.);
    json!({"op":"stock_parameter","id":id,"parameter":"position","value":position})
}
pub(crate) fn presentation(insert:&Value,rect:[f64;4],scale:f64)->Value {
    let controls=super::stock_eq::Controls::new(rect,scale);
    let pan=insert["state"]["mode"]=="pan";
    let position=insert["state"]["position"].as_f64().unwrap_or(0.).clamp(-1.,1.);
    let reading=if position.abs()<0.0005{"CENTER".to_owned()}else{
        format!("{} {:0.1}%",if position<0.{"LEFT"}else{"RIGHT"},position.abs()*100.)
    };
    json!({"balance_pan":true,"gem_surface":true,"rect":rect,"plot":controls.plot,
        "slopes":controls.slopes,"bypass":controls.bypass,"remove":controls.remove,
        "scale":scale,"bypassed":insert["bypassed"],"position":position,
        "reading":reading,"mode":if pan{"PAN"}else{"BALANCE"},
        "slope_labels":[if pan{"MODE: PAN"}else{"MODE: BALANCE"},"CENTER"],
        "title":"BALANCE / PAN","hint":"Drag position; click mode to switch"})
}

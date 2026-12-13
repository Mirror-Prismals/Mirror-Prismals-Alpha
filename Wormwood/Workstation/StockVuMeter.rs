//! Read-only Real Summer dial; stereo RMS at this exact insert position.
use serde_json::{Value,json};
pub(crate) fn presentation(insert:&Value,rect:[f64;4],scale:f64)->Value {
    let controls=super::stock_eq::Controls::new(rect,scale);
    let db=insert["level_dbfs"].as_f64().filter(|v|v.is_finite()).unwrap_or(-120.).clamp(-120.,60.);
    let vu=db+18.;
    let fraction=((10f64.powf(vu/20.)-0.1)/(10f64.powf(3./20.)-0.1)).clamp(0.,1.);
    json!({"vu_meter":true,"gem_surface":true,"rect":rect,"plot":controls.plot,
        "bypass":controls.bypass,"remove":controls.remove,"scale":scale,
        "bypassed":insert["bypassed"].as_bool().unwrap_or(false),"position":fraction,
        "reading":if db<=-78.{"−∞ VU".into()}else{format!("{vu:+.1} VU")},
        "title":"VU METER","hint":"Stereo RMS · 0 VU = −18 dBFS"})
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn calibrated_and_bounded(){
        let g=presentation(&json!({"level_dbfs":-18.,"bypassed":false}),[0.,36.,230.,132.],1.);
        assert_eq!(g["reading"],"+0.0 VU");
        assert!(super::super::plugin_surface::valid(&json!({"groups":[{"clip":[0.,0.,300.,220.],"labels":[],"graphs":[g]}]})));
        let quiet=presentation(&json!({}),[0.,36.,230.,132.],1.);
        assert_eq!(quiet["position"],0.);assert_eq!(quiet["reading"],"−∞ VU");
    }
}

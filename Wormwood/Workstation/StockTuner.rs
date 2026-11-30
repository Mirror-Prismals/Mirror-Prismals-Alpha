//! Chromatic and equal-division tuner, displayed on the stock insert surface.
use serde_json::{json,Value};
pub(crate) fn presentation(insert:&Value,rect:[f64;4],scale:f64)->Value {
    let controls=super::stock_eq::Controls::new(rect,scale);
    let state=&insert["state"];
    let divisions=state["divisions"].as_u64().unwrap_or(12).clamp(5,96) as f64;
    let reference=state["reference_hz"].as_f64().unwrap_or(440.);
    let hz=insert["frequency_hz"].as_f64().unwrap_or(0.);
    let valid=hz.is_finite()&&hz>0.&&insert["bypassed"]!=true;
    let step=if valid{divisions*(hz/reference).log2()}else{0.};
    let nearest=step.round();
    let cents=(step-nearest)*1200./divisions;
    let note=if !valid{"—".to_owned()}else if divisions==12. {
        let midi=69+nearest as i32;
        format!("{}{}",["C","C#","D","D#","E","F","F#","G","G#","A","A#","B"][midi.rem_euclid(12) as usize],midi.div_euclid(12)-1)
    }else{format!("{}/{} ({:+} oct)",(nearest as i32).rem_euclid(divisions as i32),divisions as i32,(nearest as i32).div_euclid(divisions as i32))};
    json!({"tuner":true,"gem_surface":true,"rect":rect,"plot":controls.plot,
        "slopes":controls.slopes,"bypass":controls.bypass,"remove":controls.remove,
        "scale":scale,"bypassed":insert["bypassed"],"note":note,"note_size":if divisions==12.{28.}else{17.},"valid":valid,
        "reading":if valid{format!("{hz:.2} Hz   {cents:+.1} cents")}else{"Play a single note".into()},
        "position":if valid{(step-nearest).clamp(-0.5,0.5)}else{0.},
        "slope_labels":[format!("{} EDO",divisions as u32),format!("A = {reference:.0} Hz")],
        "title":"TUNER","hint":"Click/right-click: tuning / A +/-1 Hz"})
}

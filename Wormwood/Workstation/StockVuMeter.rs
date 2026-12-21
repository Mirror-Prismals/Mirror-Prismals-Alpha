//! Real Summer dial, stereo loudness and held true peak at this insert.
use serde_json::{Value, json};
pub(crate) fn presentation(insert: &Value, rect: [f64; 4], scale: f64) -> Value {
    let controls = super::stock_eq::Controls::new(rect, scale);
    let db = insert["level_dbfs"]
        .as_f64()
        .filter(|v| v.is_finite())
        .unwrap_or(-120.)
        .clamp(-120., 60.);
    let vu = db + 18.;
    let fraction = ((10f64.powf(vu / 20.) - 0.1) / (10f64.powf(3. / 20.) - 0.1)).clamp(0., 1.);
    json!({"vu_meter":true,"gem_surface":true,"rect":rect,"plot":controls.plot,
        "bypass":controls.bypass,"remove":controls.remove,"scale":scale,
        "bypassed":insert["bypassed"].as_bool().unwrap_or(false),"position":fraction,
        "reading":if db<=-78.{"−∞ VU".into()}else{format!("{vu:+.1} VU")},
        "title":"","hint":""})
}

// Shared labels also work on hosts without a native needle renderer.
pub(crate) fn readouts(
    insert: &Value,
    graph: &Value,
    [x, y, w, h]: [f64; 4],
    c: f64,
) -> [Value; 4] {
    let db = |key: &str| match insert[key].as_f64() {
        Some(v) if v.is_finite() && v > -120. => format!("{v:.1}"),
        _ => "−∞".into(),
    };
    let label = |text: String, rect: [f64; 4], size: f64, alert: bool| {
        json!({
            "text":text,"rect":rect,"size":(size*c).min(128.),"center":true,
            "color":if alert{[255,120,78]}else{[244,241,232]}
        })
    };
    let clipped = insert["clipped"] == true;
    let peak = format!(
        "{} dBTP{}",
        db("true_peak_dbtp"),
        if clipped { "  CLIP" } else { "" }
    );
    let loudness = format!(
        "M  {} LUFS     I  {} LUFS",
        db("momentary_lufs"),
        db("integrated_lufs")
    );
    [
        label(
            graph["reading"].as_str().unwrap_or("").into(),
            [x, y, w * 0.4, 24. * c],
            11.,
            false,
        ),
        label(peak, [x + w * 0.4, y, w * 0.6, 24. * c], 11., clipped),
        label(loudness, [x, y + h - 28. * c, w, 22. * c], 11., false),
        label(
            "0 VU = −18 dBFS   ·   Click meter to reset".into(),
            [x, y + h - 5. * c, w, 18. * c],
            9.,
            false,
        ),
    ]
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calibrated_and_bounded() {
        let g = presentation(
            &json!({"level_dbfs":-18.,"bypassed":false}),
            [0., 36., 230., 132.],
            1.,
        );
        assert_eq!(g["reading"], "+0.0 VU");
        assert!(super::super::plugin_surface::valid(
            &json!({"groups":[{"clip":[0.,0.,300.,220.],"labels":[],"graphs":[g]}]})
        ));
        let insert = json!({"momentary_lufs":-15.45,"integrated_lufs":-14.1,"true_peak_dbtp":1.2,"clipped":true});
        let labels = readouts(&insert, &g, [0., 36., 230., 132.], 1.);
        assert_eq!(labels[1]["text"], "1.2 dBTP  CLIP");
        assert!(
            labels[2]["text"]
                .as_str()
                .unwrap()
                .contains("I  -14.1 LUFS")
        );
        assert!(super::super::plugin_surface::valid(
            &json!({"groups":[{"clip":[0.,0.,300.,220.],"labels":labels,"graphs":[g]}]})
        ));
        let quiet = presentation(&json!({}), [0., 36., 230., 132.], 1.);
        assert_eq!(quiet["position"], 0.);
        assert_eq!(quiet["reading"], "−∞ VU");
    }
}

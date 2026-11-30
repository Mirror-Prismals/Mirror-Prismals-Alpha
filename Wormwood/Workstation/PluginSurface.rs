//! Bounded UIOnly payload for Cardinal catalog labels, insert names and stock graphs.
use serde_json::Value;
fn numbers(v: &Value, n: usize) -> bool {
    v.as_array().is_some_and(|a| {
        a.len() == n
            && a.iter().all(|x| {
                x.as_f64()
                    .is_some_and(|f| f.is_finite() && f.abs() <= 32768.)
            })
    })
}
fn rect(v: &Value) -> bool {
    numbers(v, 4) && v[2].as_f64().unwrap() >= 0. && v[3].as_f64().unwrap() >= 0.
}
fn text(v: &Value) -> bool {
    v.as_str()
        .is_some_and(|s| s.len() <= 1024 && !s.chars().any(char::is_control))
}
pub(crate) fn valid(v: &Value) -> bool {
    if v.is_null() {
        return true;
    }
    v["groups"].as_array().is_some_and(|groups| {
        groups.len() <= 16
            && groups.iter().all(|g| {
                rect(&g["clip"])
                    && (g["accessibility"].is_null()||g["accessibility"].as_array().is_some_and(|a|a.len()<=1024&&a.iter().all(|v|text(&v["id"])&&text(&v["label"])&&rect(&v["rect"])&&matches!(v["role"].as_str(),Some("button"|"slider"|"text"))&&(v["role"]!="slider"||v["value"].as_f64().is_some_and(|n|n.is_finite()&&(0. ..=1.).contains(&n))))))
                    && (g["frosted_glass"].is_null() || g["frosted_glass"].as_array().is_some_and(|a|a.len()<=8&&a.iter().all(rect)))
                    && g["labels"].as_array().is_some_and(|labels| {
                        labels.len() <= 256
                            && labels.iter().all(|l| {
                                text(&l["text"])
                                    && (l["icon"].is_null() || rect(&l["icon"]))
                                    && rect(&l["rect"])
                                    && l["size"]
                                        .as_f64()
                                        .is_some_and(|n| n.is_finite() && n > 0. && n <= 128.)
                                    && numbers(&l["color"], 3)
                            })
                    })
                    && (g["workspace_demo"].is_null() || (rect(&g["workspace_demo"]["rect"])
                        && g["workspace_demo"]["option"].as_u64().is_some_and(|n|n<4)
                        && g["workspace_demo"]["seconds"].as_f64().is_some_and(|n|n.is_finite()&&n>=0.)
                        && g["workspace_demo"]["selected"].is_boolean()
                        && g["workspace_demo"]["png"].as_str().is_some_and(|s|s.len()<=4_194_304&&s.bytes().all(|c|c.is_ascii_alphanumeric()||matches!(c,b'+'|b'/'|b'=')))))
                    && (g["browser_faces"].is_null()
                        || g["browser_faces"].as_array().is_some_and(|faces| {
                            faces.len() <= 8192
                                && faces.iter().all(|f| {
                                    rect(&f["rect"])
                                        && (f["polygon"].is_null() || f["polygon"].as_array().is_some_and(|p|p.len()==4&&p.iter().all(|v|numbers(v,2))))
                                        && (f["theme_gradient"].is_null() || (numbers(&f["theme_gradient"]["a"],3)
                                            && numbers(&f["theme_gradient"]["b"],3) && numbers(&f["theme_gradient"]["params"],4)
                                            && f["theme_gradient"]["selected"].is_boolean()))
                                        && (f["chevron"].is_null() || f["chevron"].is_boolean())
                                        && (f["gem"].is_null() || (f["gem"].is_boolean() && f["active"].is_boolean()))
                                        && numbers(&f["color"], 3)
                                        && f["color"]
                                            .as_array()
                                            .unwrap()
                                            .iter()
                                            .all(|v| (0.0..=255.0).contains(&v.as_f64().unwrap()))
                                        && f["radius"].as_f64().is_some_and(|n| {
                                            n.is_finite() && (0.0..=128.0).contains(&n)
                                        })
                                        && f["alpha"].as_f64().is_some_and(|n| {
                                            n.is_finite() && (0.0..=1.0).contains(&n)
                                        })
                                })
                        }))
                    && (g["preview_artwork"].is_null() || g["preview_artwork"].as_array().is_some_and(|art| {
                        art.len()<=32 && art.iter().all(|a|rect(&a["rect"]) && matches!(a["preview"].as_str(),Some("audio"|"midi"|"cc"|"cc3d"|"comp"|"matrix"|"mix"|"eq"|"tape"))
                            && (a["preview"]!="tape" || ((a["waveform_rows"].is_null() || a["waveform_rows"].as_array().is_some_and(|rows|rows.len()<=512&&rows.iter().all(|r|numbers(r,10)))) && matches!(a["clip_finish"].as_str(),Some("liquid-ink"|"porcelain"|"porcelain-bare"|"classic-tape"|"aluminum"|"black-aluminum"))))
                            && (a["preview"]!="eq" || valid(&serde_json::json!({"groups":[{"clip":a["rect"],"labels":[],"graphs":[a["eq"]]}]}))))
                    }))
                    && (g["preview_images"].is_null() || g["preview_images"].as_array().is_some_and(|images| {
                        images.len()<=32 && images.iter().all(|image| rect(&image["rect"])
                            && (image["liquid_color"].is_null() || image["liquid_color"].as_u64().is_some_and(|n|n<=0xffffff))
                            && image["png"].as_str().is_some_and(|data|data.len()<=4_194_304 && data.bytes().all(|c|c.is_ascii_alphanumeric()||matches!(c,b'+'|b'/'|b'='))))
                    }))
                    && (g["graphs"].is_null()
                        || g["graphs"].as_array().is_some_and(|graphs| {
                            graphs.len() <= 16
                                && graphs.iter().all(|a| {
                                    ["rect", "plot", "bypass", "remove"]
                                        .iter()
                                        .all(|k| rect(&a[*k]))
                                        && a["slopes"]
                                            .as_array()
                                            .is_some_and(|s| s.len() == 2 && s.iter().all(rect))
                                        && numbers(&a["edges"], 2)
                                        && text(&a["title"])
                                        && (a["phase"].is_null() || (rect(&a["phase"]) && matches!(a["phase_label"].as_str(),Some("Minimum"|"Linear"))))
                                        && a["slope_labels"]
                                            .as_array()
                                            .is_some_and(|s| s.len() == 2 && s.iter().all(text))
                                        && ["gain_y", "zero_y", "scale"].iter().all(|k| {
                                            a[*k]
                                                .as_f64()
                                                .is_some_and(|n| n.is_finite() && n.abs() <= 32768.)
                                        })
                                        && a["response"].as_array().is_some_and(|s| {
                                            s.len() <= 97 && s.iter().all(|p| numbers(p, 2))
                                        })
                                })
                        }))
            })
    })
}

pub(crate) fn label_text(text: &str, limit: usize) -> String {
    let mut result = String::new();
    for c in text.chars().filter(|c| !c.is_control()) {
        if result.len() + c.len_utf8() > limit {
            break;
        }
        result.push(c);
    }
    result
}

/// Panel lettering belongs to the existing etched/laser shader packet. Never
/// add a second native text layer over it, or change fonts/sizes to compensate.
/// Call after assembling the Browser/Properties header as well as its content.
/// Native selection faces, file icons and separate preview-image cards remain.
pub(crate) fn strip_embedded_panel_text(groups: &mut [Value]) {
    for group in groups {
        if group["preview_images"].is_array() { continue; }
        if let Some(labels) = group["labels"].as_array_mut() {
            labels.retain(|label| label["icon"].is_array());
            for label in labels { label["text"] = Value::String(String::new()); }
        }
    }
}

#[cfg(test)]
mod panel_text_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn browser_headers_and_properties_leave_no_duplicate_native_text() {
        for page in ["browser", "properties"] {
            let face=json!({"rect":[0.,0.,100.,32.],"alpha":0.5});
            let mut groups=vec![json!({"page":page,"labels":[
                {"text":"BROWSER"},{"text":"PROPERTIES"},{"text":"TRACKS"},
                {"text":"Sample.wav","icon":[2.,34.,16.,16.],"rect":[20.,34.,100.,24.]}
            ],"browser_faces":[face.clone()]})];
            strip_embedded_panel_text(&mut groups);
            assert_eq!(groups[0]["browser_faces"],json!([face]));
            let labels=groups[0]["labels"].as_array().unwrap();
            assert_eq!(labels.len(),1);
            assert_eq!(labels[0]["text"],"");
            assert_eq!(labels[0]["icon"],json!([2.,34.,16.,16.]));
        }
    }
    #[test]
    fn separate_preview_cards_are_not_panel_engraving() {
        let mut groups=vec![json!({"labels":[{"text":"Preview"}],"preview_images":[]})];
        let original=groups.clone();
        strip_embedded_panel_text(&mut groups);
        assert_eq!(groups,original);
    }
}

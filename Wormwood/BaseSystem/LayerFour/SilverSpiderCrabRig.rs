//! Appearance bridge only; Prismals owns the model, animation and silver shading.
use serde_json::{Value, json};
pub(crate) fn animate(vertices: &mut [[f32; 6]], instance: &Value) -> Result<(), String> {
    let value = crate::modding::call_selected("prismals", "Prismals.AnimateSilverSpiderCrab", &json!({"vertices":vertices,"instance":instance}))?;
    let result: Vec<[f32; 6]> = serde_json::from_value(value).map_err(|e| e.to_string())?;
    if result.len() != vertices.len() || result.iter().flatten().any(|x| !x.is_finite()) {
        return Err("invalid Prismals crab appearance vertices".into());
    }
    vertices.copy_from_slice(&result);
    Ok(())
}

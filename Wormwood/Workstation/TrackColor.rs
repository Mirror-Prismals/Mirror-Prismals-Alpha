//! One document-owned track color shared by clips, lane handles and routing.
use serde_json::{Value, json};
pub(crate) const DEFAULT: u32 = 0x371d2e;
// The chromatic entries from Color Distortion Ultra's 21 Colors palette;
// black, white and gray are omitted for new track identities.
pub(crate) const NEW_TRACK_COLORS: [u32; 18] = [
    0xFF0000, 0xFF0080, 0xFF8080, 0xFF8000, 0x00FF80, 0x80FF80,
    0x00FF00, 0x00FFFF, 0x8000FF, 0xFF80FF, 0x0000FF, 0x0080FF,
    0x8080FF, 0xFF00FF, 0x80FF00, 0x80FFFF, 0xFFFF00, 0xFFFF80,
];

/// Choose once on the control side; the document stores the result for all
/// rendering, edits, undo and saving. Legacy tracks retain DEFAULT on load.
pub(crate) fn new_color() -> u32 {
    use std::collections::hash_map::RandomState;
    use std::hash::BuildHasher;
    use std::sync::{LazyLock, atomic::{AtomicU64, Ordering}};
    static RANDOM: LazyLock<RandomState> = LazyLock::new(RandomState::new);
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let value = RANDOM.hash_one(NEXT.fetch_add(1, Ordering::Relaxed));
    NEW_TRACK_COLORS[(value % NEW_TRACK_COLORS.len() as u64) as usize]
}

pub(crate) const PRESETS: [(&str, u32); 10] = [
    ("Burgundy", DEFAULT),
    ("Rose", 0xb84e76),
    ("Orange", 0xd97b32),
    ("Gold", 0xc6a33d),
    ("Green", 0x3b9b67),
    ("Teal", 0x329b9c),
    ("Blue", 0x487dc4),
    ("Violet", 0x8665bd),
    ("Silver", 0xaab6c8),
    ("White", 0xffffff),
];
pub(crate) fn default_color() -> u32 {
    DEFAULT
}
pub(crate) fn parse(v: &Value) -> Result<u32, String> {
    if let Some(n) = v.as_u64().filter(|n| *n <= 0xffffff) {
        return Ok(n as u32);
    }
    if let Some(s) = v.as_str() {
        let s = s.strip_prefix('#').unwrap_or(s);
        if s.len() == 6 && s.bytes().all(|c| c.is_ascii_hexdigit()) {
            return u32::from_str_radix(s, 16).map_err(|_| "Track color must be #RRGGBB".into());
        }
    }
    Err("Track color must be #RRGGBB or a 24-bit RGB integer".into())
}
pub(crate) fn from_row(row: &Value) -> u32 {
    parse(&row["color"]).unwrap_or(DEFAULT)
}
pub(crate) fn rgb(color: u32) -> [f64; 3] {
    [
        ((color >> 16) & 255) as f64 / 255.,
        ((color >> 8) & 255) as f64 / 255.,
        (color & 255) as f64 / 255.,
    ]
}
pub(crate) fn accent(color: u32) -> [f64; 3] {
    let c = rgb(color);
    let peak = c.into_iter().fold(0f64, f64::max);
    if peak < 0.01 {
        [0.42; 3]
    } else {
        c.map(|v| v / peak * 0.9)
    }
}
pub(crate) fn label(color: u32) -> [f64; 3] {
    accent(color).map(|v| v * 0.75 + 0.25)
}
pub(crate) fn menu(track: &Value) -> Vec<Value> {
    let current = from_row(track);
    let mut colors:Vec<_>=PRESETS.iter().enumerate().map(|(i,(label,color))|json!({"label":label,"value":100+i,"color":color,"checked":*color==current})).collect();
    colors.push(json!({"label":"Custom color (#RRGGBB)…","value":200}));
    let mut menu = vec![json!({"label":"Color","value":-1,"children":colors})];
    if track["mida"] == true {
        menu.push(json!({"label":"Edit Mida clip…","value":302}));
    }
    if track["kind"] == "audio" {
        menu.push(json!({"label":"Audio lanes…","value":300}));
    }
    if track["kind"] == "cc" || track["kind"] == "cc3d" {
        menu.push(json!({"label":"Show / hide component lanes","value":301}));
    }
    menu
}
pub(crate) fn open(host: &mut crate::host::Host, id: &str) -> Result<(), String> {
    let snapshot = host.invoke("WorkstationDataSystem.Snapshot", Value::Null)?;
    let track = snapshot["tracks"]
        .as_array()
        .and_then(|r| r.iter().find(|t| t["id"] == id))
        .ok_or("Track no longer exists")?;
    let choice =
        host.invoke("PluginConnectionSystem.Menu", json!({"items":menu(track)}))?["selection"]
            .as_i64()
            .unwrap_or(-1);
    if choice == 302 {
        let clips=snapshot["clips"].as_array().ok_or("Missing clip list")?;
        let clip=clips.iter().find(|c|c["track"]==id).ok_or("Double-click the Mida lane to create its first clip")?;
        return super::mida::edit(host,clip["id"].as_str().ok_or("Missing clip identity")?);
    }
    if choice == 300 {
        return super::audio_playlist_menu::open(host, id);
    }
    if choice == 301 {
        let fresh = host.invoke("WorkstationDataSystem.Snapshot", Value::Null)?;
        host.invoke(
            "WorkstationDataSystem.AudioPlaylist",
            json!({"document_revision":fresh["revision"],"id":id,"action":"toggle_lanes"}),
        )?;
        return Ok(());
    }
    let color = if (100..100 + PRESETS.len() as i64).contains(&choice) {
        PRESETS[(choice - 100) as usize].1
    } else if choice == 200 {
        let reply=host.invoke("PluginConnectionSystem.Menu",json!({"text_entry":{"title":"TRACK COLOR — #RRGGBB","value":format!("#{:06X}",from_row(track))}}))?;
        if reply["cancelled"] == true {
            return Ok(());
        }
        parse(&reply["name"])?
    } else {
        return Ok(());
    };
    // Re-read after the native menu closes; never overwrite a stale track name.
    let fresh = host.invoke("WorkstationDataSystem.Snapshot", Value::Null)?;
    let t = fresh["tracks"]
        .as_array()
        .and_then(|r| r.iter().find(|t| t["id"] == id))
        .ok_or("Track no longer exists")?;
    host.invoke("WorkstationDataSystem.PutTrack",json!({"document_revision":fresh["revision"],"id":id,"name":t["name"],"kind":t["kind"],"color":color,"undo_label":"Change track color"}))?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn colors_are_bounded_and_menu_tracks_current_identity() {
        assert_eq!(parse(&json!("#487DC4")).unwrap(), 0x487dc4);
        for bad in [
            json!(-1),
            json!(0x1000000u32),
            json!("#123"),
            json!("#GG0000"),
        ] {
            assert!(parse(&bad).is_err());
        }
        let menu = menu(&json!({"kind":"audio","color":0x487dc4}));
        assert_eq!(menu[0]["label"], "Color");
        assert_eq!(menu[0]["children"][6]["checked"], true);
        assert_eq!(menu[1]["value"], 300);
    }
}

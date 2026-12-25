//! DAW command preferences. Loaded/saved on the UI thread, never on audio callbacks.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{cell::RefCell, collections::BTreeMap};
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Binding {
    pub key: i32,
    pub mods: i32,
}
pub(crate) struct Command {
    pub id: &'static str,
    pub label: &'static str,
    pub key: i32,
    pub mods: i32,
    pub event: bool,
}
const CMD: i32 = crate::platform_profile::CURRENT.command_mask();
pub(crate) const COMMANDS: &[Command] = &[
    Command {
        id: "transport_toggle_pressed",
        label: "Play / pause",
        key: 32,
        mods: 0,
        event: true,
    },
    Command {
        id: "undo",
        label: "Undo",
        key: 90,
        mods: CMD,
        event: false,
    },
    Command {
        id: "redo",
        label: "Redo",
        key: 90,
        mods: CMD | 1,
        event: false,
    },
    Command {
        id: "select_all",
        label: "Select all",
        key: 65,
        mods: CMD,
        event: false,
    },
    Command {
        id: "deselect_pressed",
        label: "Deselect",
        key: 68,
        mods: CMD,
        event: true,
    },
    Command {
        id: "split_clip_pressed",
        label: "Split clip",
        key: 69,
        mods: CMD,
        event: true,
    },
    Command {
        id: "create_range_pressed",
        label: "Create range clip",
        key: 77,
        mods: CMD | 1,
        event: true,
    },
    Command {
        id: "loop_range_pressed",
        label: "Toggle looping",
        key: 76,
        mods: CMD,
        event: true,
    },
    Command {
        id: "freeze_track_pressed",
        label: "Freeze track",
        key: 70,
        mods: 0,
        event: true,
    },
    Command {
        id: "preamp_switch_pressed",
        label: "Switch preamp",
        key: 90,
        mods: 0,
        event: true,
    },
    Command {
        id: "export",
        label: "Export",
        key: 69,
        mods: CMD | 1,
        event: true,
    },
    Command {
        id: "delete",
        label: "Delete selection",
        key: 259,
        mods: 0,
        event: false,
    },
    Command {
        id: "draw",
        label: "Draw tool",
        key: 80,
        mods: 0,
        event: false,
    },
    Command {
        id: "paint",
        label: "Paint tool",
        key: 66,
        mods: 0,
        event: false,
    },
    Command {
        id: "snap_toggle",
        label: "Toggle snapping",
        key: 71,
        mods: 0,
        event: false,
    },
    Command {
        id: "quick_search_pressed",
        label: "Quick search",
        key: 32,
        mods: 4,
        event: true,
    },
    Command {
        id: "home",
        label: "Go to start",
        key: 268,
        mods: 0,
        event: false,
    },
    Command { id:"audio_punch_pressed", label:"Toggle audio punch from selection", key:80, mods:CMD|1, event:true },
    Command { id:"game_move_forward", label:"Game: Move forward", key:87, mods:0, event:false },
    Command { id:"game_move_backward", label:"Game: Move backward", key:83, mods:0, event:false },
    Command { id:"game_move_left", label:"Game: Move left", key:65, mods:0, event:false },
    Command { id:"game_move_right", label:"Game: Move right", key:68, mods:0, event:false },
    Command { id:"game_jump", label:"Game: Jump / fly up / swim up", key:32, mods:0, event:false },
    Command { id:"game_descend_sprint", label:"Game: Sprint / fly down", key:340, mods:0, event:false },
    Command { id:"game_fly_boost", label:"Game: Fast flight / dive", key:341, mods:0, event:false },
    Command { id:"copy_notes", label:"Piano roll: Copy notes", key:67, mods:CMD, event:true },
    Command { id:"paste_notes", label:"Piano roll: Paste notes", key:86, mods:CMD, event:true },
    Command { id:"mute_selection", label:"Piano roll: Mute / unmute notes", key:48, mods:0, event:true },
];
pub(crate) const GAME_CONTROLS_START:usize=18;
#[derive(Default)]
struct State {
    loaded: bool,
    overrides: BTreeMap<String, Option<Binding>>,
}
thread_local! { static STATE:RefCell<State>=RefCell::new(State::default()); }
fn path() -> Result<std::path::PathBuf, String> {
    super::settings::preferences_path()
        .map(|p| p.with_file_name("controls.json"))
        .ok_or("Settings folder unavailable".into())
}
fn valid(b: Binding) -> bool {
    matches!(b.key,32|39|44..=57|59|61|65..=93|96|161|162|256..=269|280..=284|290..=314|320..=336|340..=348)
        && b.mods >= 0
        && b.mods <= 15
}
fn load(s: &mut State) {
    if s.loaded {
        return;
    }
    s.loaded = true;
    if let Some(map) = path()
        .ok()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice::<BTreeMap<String, Option<Binding>>>(&b).ok())
    {
        s.overrides = map
            .into_iter()
            .filter(|(id, b)| COMMANDS.iter().any(|c| c.id == id) && b.is_none_or(valid))
            .collect();
    }
}
fn effective(s: &State, i: usize) -> Option<Binding> {
    s.overrides
        .get(COMMANDS[i].id)
        .copied()
        .unwrap_or(Some(Binding {
            key: COMMANDS[i].key,
            mods: COMMANDS[i].mods,
        }))
}
pub(crate) fn binding(i: usize) -> Option<Binding> {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        load(&mut s);
        effective(&s, i)
    })
}
pub(crate) fn matches(id: &str, key: i32, mods: i32) -> bool {
    COMMANDS
        .iter()
        .position(|c| c.id == id)
        .and_then(binding)
        .is_some_and(|b| b.key == key && b.mods == mods & 15)
}
pub(crate) fn label(b: Option<Binding>) -> String {
    let Some(b) = b else {
        return "Unassigned".into();
    };
    let mut s = String::new();
    for (mask, name) in [
        (
            8,
            if crate::platform_profile::CURRENT.command_uses_super() {
                "Cmd+"
            } else {
                "Super+"
            },
        ),
        (2, "Ctrl+"),
        (4, "Alt+"),
        (1, "Shift+"),
    ] {
        if b.mods & mask != 0 {
            s.push_str(name);
        }
    }
    s.push_str(&match b.key {
        32 => "Space".into(),
        257 => "Enter".into(),
        258 => "Tab".into(),
        259 => "Backspace".into(),
        261 => "Delete".into(),
        268 => "Home".into(),
        269 => "End".into(),
        266 => "Page Up".into(),
        267 => "Page Down".into(),
        340 => "Left Shift".into(),
        344 => "Right Shift".into(),
        341 => "Left Ctrl".into(),
        345 => "Right Ctrl".into(),
        342 => "Left Alt".into(),
        346 => "Right Alt".into(),
        343 => "Left Super".into(),
        347 => "Right Super".into(),
        290..=314 => format!("F{}", b.key - 289),
        32..=126 => (b.key as u8 as char).to_string(),
        _ => format!("Key {}", b.key),
    });
    s
}
pub(crate) fn set(i: usize, b: Option<Binding>) -> Result<(), String> {
    change(Some((i, b)))
}
pub(crate) fn restore(i: usize) -> Result<(), String> {
    set(
        i,
        Some(Binding {
            key: COMMANDS[i].key,
            mods: COMMANDS[i].mods,
        }),
    )
}
pub(crate) fn reset() -> Result<(), String> {
    change(None)
}
fn change(edit: Option<(usize, Option<Binding>)>) -> Result<(), String> {
    STATE.with(|state| {
        let mut s = state.borrow_mut();
        load(&mut s);
        if let Some((i, Some(b))) = edit {
            let is_game=COMMANDS[i].id.starts_with("game_");
            if !valid(b)
                || matches!(b.key,256..=258|44) || (!is_game&&matches!(b.key,262..=265))
                || b == (Binding { key: 81, mods: CMD })
            {
                return Err(
                    "Reserved for navigation, pause or quit. Choose another shortcut.".into(),
                );
            }
            if let Some(other) =
                (0..COMMANDS.len()).find(|j| *j != i && effective(&s, *j) == Some(b))
            {
                return Err(format!(
                    "Already assigned to {}. Clear that shortcut first.",
                    COMMANDS[other].label
                ));
            }
        }
        let mut next = s.overrides.clone();
        if let Some((i, b)) = edit {
            next.insert(COMMANDS[i].id.into(), b);
        } else {
            next.clear();
        }
        let path = path()?;
        std::fs::create_dir_all(path.parent().ok_or("Settings folder unavailable")?)
            .map_err(|e| e.to_string())?;
        let temporary = path.with_extension("json.tmp");
        std::fs::write(
            &temporary,
            serde_json::to_vec_pretty(&next).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        std::fs::rename(&temporary, &path).map_err(|e| e.to_string())?;
        s.overrides = next;
        Ok(())
    })
}
/// Shared desktop game controls use the same persisted bindings as the DAW.
/// Touch controls remain a separate mobile input scheme.
pub(crate) fn game_movement(held:impl Fn(i32)->bool)->([bool;6],bool){
    let mut movement=[false;6];
    for (offset,value) in movement.iter_mut().enumerate(){
        *value=binding(GAME_CONTROLS_START+offset).is_some_and(|b|held(b.key));
    }
    let boost=binding(GAME_CONTROLS_START+6).is_some_and(|b|held(b.key));
    (movement,boost)
}
/// Only customized commands replace the legacy path, preserving existing defaults.
pub(crate) fn apply(
    editor: &mut Value,
    held: impl Fn(i32) -> bool,
    mods: i32,
    presses: &[[i32; 2]],
) {
    STATE.with(|state| {
        let mut s = state.borrow_mut();
        load(&mut s);
        let custom_active = COMMANDS.iter().enumerate().any(|(i, c)| {
            !c.id.starts_with("game_") && s.overrides.contains_key(c.id)
                && effective(&s, i).is_some_and(|b| {
                    held(b.key) && mods == b.mods
                        || presses.iter().any(|e| e[0] == b.key && e[1] & 15 == b.mods)
                })
        });
        for (i, c) in COMMANDS.iter().enumerate() {
            if c.id.starts_with("game_") {continue;}
            if !s.overrides.contains_key(c.id) && !matches!(c.id,"audio_punch_pressed"|"copy_notes"|"paste_notes"|"mute_selection") {
                if custom_active {
                    editor[c.id] = false.into();
                    match c.id {
                        "transport_toggle_pressed" => {
                            editor["transport_toggle_timeline_pressed"] = false.into()
                        }
                        "preamp_switch_pressed" => editor["preamp_switch"] = false.into(),
                        _ => {}
                    }
                }
                continue;
            }
            let active = effective(&s, i).is_some_and(|b| {
                if c.event {
                    presses.iter().any(|e| e[0] == b.key && e[1] & 15 == b.mods)
                } else {
                    held(b.key) && mods == b.mods
                }
            });
            editor[c.id] = active.into();
            if active && matches!(c.id,"delete"|"home") {editor["remapped_edit"]=true.into();}
            match c.id {
                "transport_toggle_pressed" => {
                    editor["transport_toggle_timeline_pressed"] = active.into()
                }
                "preamp_switch_pressed" => editor["preamp_switch"] = active.into(),
                _ => {}
            }
        }
    });
}

pub(crate) fn fresh_session(){STATE.with(|s|*s.borrow_mut()=State::default());}

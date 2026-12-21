//! Insert edits sit in the same ordered journal as clip edits. Store an
//! inverse for the changed insert only. Regular timeline edits never ask a
//! native controller for state, and undoing an effect leaves the other
//! effects' open editors and DSP history alone.
use super::super::project;
use super::{Change, Entry, State};
use serde_json::{Value, json};

fn rows(status: &Value) -> impl Iterator<Item = &Value> {
    status["inserts"].as_array().into_iter().flatten()
}

fn row(status: &Value, id: u64) -> Result<&Value, String> {
    rows(status)
        .find(|p| p["id"] == id)
        .ok_or_else(|| "Insert has changed".into())
}

fn slot(status: &Value, selected: &Value, include_instrument: bool) -> usize {
    rows(status)
        .take_while(|p| p["id"] != selected["id"])
        .filter(|p| {
            p["plugin_id"] != "Metronome"
                && p["track"] == selected["track"]
                && p["chain"].as_str().unwrap_or("playback")
                    == selected["chain"].as_str().unwrap_or("playback")
                && (include_instrument || p["instrument"] != true)
        })
        .count()
}

fn save_bytes(state: &State, id: u64) -> Result<Vec<u8>, String> {
    let mut saved = state.plugins.command(&json!({"op":"save","id":id}))?;
    serde_json::from_value(saved["state"].take())
        .map_err(|_| "The insert did not return a valid state".into())
}

pub(super) struct Saved {
    metadata: Value,
    // A vendor state can be many MiB. Do not retain an expanded JSON number
    // per byte, or large parameter catalogs and live meter data.
    bytes: Vec<u8>,
    slot: usize,
    offline: bool,
}

impl Saved {
    fn take(state: &State, status: &Value, id: u64) -> Result<Self, String> {
        let item = row(status, id)?;
        let offline = item["offline_placeholder"] == true;
        let mut metadata = if offline {
            state
                .plugins
                .missing_row(id)
                .ok_or("Missing offline insert")?
        } else {
            let mut m = json!({});
            for key in [
                "id",
                "track",
                "chain",
                "name",
                "plugin_id",
                "stock",
                "format",
                "instrument",
                "bypassed",
                "owner_kind",
            ] {
                if let Some(v) = item.get(key) {
                    m[key] = v.clone();
                }
            }
            m
        };
        let bytes = if offline {
            serde_json::from_value(metadata["saved_state"].take()).map_err(|e| e.to_string())?
        } else {
            save_bytes(state, id)?
        };
        Ok(Self {
            metadata,
            bytes,
            slot: slot(status, item, offline),
            offline,
        })
    }
    fn id(&self) -> u64 {
        self.metadata["id"].as_u64().unwrap()
    }
    fn restore(&self, s: &State) -> Result<(), String> {
        let mut item = self.metadata.clone();
        item["saved_state"] = json!(self.bytes);
        if self.offline {
            return s.plugins.keep_missing(
                self.slot,
                item,
                "Reopen after installing this device".into(),
            );
        }
        let catalog = s.plugins.status();
        project::restore_insert(s, &item, &catalog)?;
        // Native instruments are pinned ahead of effects. The metronome is a
        // separate generator, never a position in the effect chain.
        if item["instrument"] != true && item["plugin_id"] != "Metronome" {
            let status = s.plugins.status();
            let selected = row(&status, self.id())?;
            if slot(&status, selected, false) != self.slot {
                if let Err(e) = s
                    .plugins
                    .command(&json!({"op":"reorder","id":self.id(),"index":self.slot}))
                {
                    s.plugins.command(&json!({"op":"remove","id":self.id()}))?;
                    return Err(e);
                }
            }
        }
        Ok(())
    }
}

pub(super) enum Action {
    Replace {
        remove: Option<u64>,
        restore: Option<Saved>,
    },
    Control(Value),
    State {
        id: u64,
        bytes: Vec<u8>,
    },
}

impl Action {
    fn references(&self, lost: &mut std::collections::BTreeSet<u64>) -> bool {
        match self {
            Self::Control(q) => q["id"].as_u64().is_some_and(|id| lost.contains(&id)),
            Self::State { id, .. } => lost.contains(id),
            Self::Replace { remove, restore } => {
                // Walking history newest to oldest, an instrument exchange
                // links the lost instance to the one it replaced.
                if remove.is_some_and(|id| lost.contains(&id)) {
                    if let Some(saved) = restore {
                        lost.insert(saved.id());
                    }
                    true
                } else {
                    false
                }
            }
        }
    }
    fn prior(s: &State, status: &Value, q: &Value) -> Result<Self, String> {
        let id = q["id"].as_u64().ok_or("Missing insert ID")?;
        let p = row(status, id)?;
        let inverse = match q["op"].as_str() {
            Some("remove") => Self::Replace {
                remove: None,
                restore: Some(Saved::take(s, status, id)?),
            },
            Some("bypass") => Self::Control(json!({"op":"bypass","id":id,"value":p["bypassed"]})),
            Some("transfer") => Self::Control(json!({"op":"transfer","id":id,"chain":p["chain"],
                "track":p["track"],"track_kind":"audio","index":slot(status,p,false)})),
            Some("move" | "reorder") => {
                Self::Control(json!({"op":"reorder","id":id,"index":slot(status,p,false)}))
            }
            Some("parameter") => {
                let parameter = q["parameter"]
                    .as_u64()
                    .and_then(|n| u32::try_from(n).ok())
                    .ok_or("Invalid parameter")?;
                let value = s
                    .plugins
                    .read_automation(id, parameter)
                    .ok_or("This parameter does not support readback")?;
                Self::Control(json!({"op":"parameter","id":id,"parameter":parameter,"value":value}))
            }
            Some("restore" | "stock_parameter" | "load_deck") => Self::State {
                id,
                bytes: save_bytes(s, id)?,
            },
            _ => return Err("Not an undoable control".into()),
        };
        Ok(inverse)
    }

    pub(super) fn size(&self) -> usize {
        match self {
            Self::State { bytes, .. } => bytes.len(),
            Self::Replace {
                restore: Some(saved),
                ..
            } => saved.bytes.len(),
            _ => 0,
        }
    }

    // On a failed replay the journal keeps its original action. In particular
    // an unavailable plug-in can be installed and Undo retried.
    pub(super) fn flip(&mut self, s: &State) -> Result<(), String> {
        let status = s.plugins.status();
        let inverse = match self {
            Self::Control(q) => {
                let action = Self::prior(s, &status, q)?;
                s.plugins.command(q)?;
                action
            }
            Self::State { id, bytes } => {
                let current = save_bytes(s, *id)?;
                s.plugins
                    .command(&json!({"op":"restore","id":*id,"state":bytes}))?;
                Self::State {
                    id: *id,
                    bytes: current,
                }
            }
            Self::Replace { remove, restore } => {
                let current = remove.map(|id| Saved::take(s, &status, id)).transpose()?;
                if let Some(id) = *remove {
                    s.plugins.command(&json!({"op":"remove","id":id}))?;
                }
                if let Some(saved) = restore {
                    if let Err(error) = saved.restore(s) {
                        if let Some(old) = &current {
                            old.restore(s)?;
                        }
                        return Err(error);
                    }
                }
                Self::Replace {
                    remove: restore.as_ref().map(Saved::id),
                    restore: current,
                }
            }
        };
        *self = inverse;
        Ok(())
    }
}

impl State {
    /// Runs under the control-side document lock. Capture *before* a native
    /// remove/replacement destroys the instance. A failed command cannot push
    /// an entry or invalidate the redo branch.
    pub(crate) fn plugin_edit(&mut self, q: &Value, status: &Value) -> Result<Value, String> {
        let op = q["op"].as_str().unwrap_or_default();
        let label = match op {
            "add" => "Add insert",
            "remove" => "Remove insert",
            "bypass" => "Bypass insert",
            "move" | "reorder" | "transfer" => "Move insert",
            "restore" => "Restore insert",
            "stock_parameter" if q["parameter"] == "reset_meter" => return self.plugins.command(q),
            "stock_parameter" | "parameter" => "Adjust insert",
            "load_deck" => "Load sample",
            _ => return self.plugins.command(q),
        };
        let writing = self.automation_writing();
        if self.undo.depth != 0 && !writing {
            return Err("Finish the current edit before changing inserts".into());
        }
        let stale = self.undo.revision.is_some_and(|r| r != self.revision);
        let gesture = q["gesture"]
            .as_u64()
            .filter(|_| matches!(op, "stock_parameter" | "parameter"))
            .map(|serial| format!("insert:{}:{}:{serial}", q["id"], q["parameter"]))
            .unwrap_or_default();
        // Consecutive changes from the same pointer press share the initial
        // value. Do not serialize stock state on every pointer update.
        let merge =
            !stale
                && !gesture.is_empty()
                && self.undo.redo.is_empty()
                && self.undo.undo.back().is_some_and(|e| {
                    e.merge_key == gesture && matches!(e.change, Change::Insert(_))
                });
        let mut unavailable = None;
        let action = if writing || merge {
            None
        } else if op == "add" {
            // Adding an instrument may replace the existing one in the host.
            // Save that instrument before allowing the exchange.
            let instrument = status["catalog"].as_array().into_iter().flatten().any(|p| {
                p["instrument"] == true
                    && ((q["stock"].is_string() && p["stock"] == q["stock"])
                        || (q["index"].is_u64() && p["index"] == q["index"]))
            });
            let replaced = rows(status)
                .find(|p| instrument && p["track"] == q["track"] && p["instrument"] == true)
                .and_then(|p| p["id"].as_u64())
                .map(|id| Saved::take(self, status, id))
                .transpose()?;
            Some(Action::Replace {
                remove: None,
                restore: replaced,
            })
        } else {
            // Some external processors cannot serialize their state. Never
            // fabricate a default-state undo that changes the performance.
            match Action::prior(self, status, q) {
                Ok(a) => Some(a),
                Err(e) => {
                    unavailable = Some(e);
                    None
                }
            }
        };
        let result = self.plugins.command(q)?;
        let action = action.and_then(|a| {
            if op != "add" {
                return Some(a);
            }
            let Action::Replace { restore, .. } = a else {
                return None;
            };
            let added =
                rows(&result).find(|p| !rows(status).any(|old| old["id"] == p["id"]))?["id"]
                    .as_u64()?;
            Some(Action::Replace {
                remove: Some(added),
                restore: restore.filter(|old| row(&result, old.id()).is_err()),
            })
        });
        self.plugin_changed();
        if stale {
            self.undo = Box::default();
        }
        self.undo.revision = Some(self.revision);
        if let Some(action) = action {
            self.undo.push(Entry {
                change: Change::Insert(action),
                label: label.into(),
                merge_key: gesture,
            });
        } else if !merge {
            self.undo.redo.clear();
            if let Some(reason) = unavailable {
                self.undo.status = format!("{label} cannot be undone. {reason}");
                if op == "remove"
                    && let Some(id) = q["id"].as_u64()
                {
                    // Removing an unsavable third-party instance must not
                    // leave a dangling undo command blocking unrelated edits.
                    let mut lost = std::collections::BTreeSet::from([id]);
                    let mut kept = std::collections::VecDeque::new();
                    while let Some(entry) = self.undo.undo.pop_back() {
                        if !matches!(&entry.change,Change::Insert(action) if action.references(&mut lost))
                        {
                            kept.push_front(entry);
                        }
                    }
                    self.undo.undo = kept;
                }
            }
        }
        Ok(result)
    }
}

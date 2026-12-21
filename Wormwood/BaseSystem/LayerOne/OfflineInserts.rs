//! Desktop sessions may contain a plug-in from a different OS or a disabled
//! stock mod. Keep the original opaque bytes away from UI packets. Reopening
//! after installation retries the original identity without a special format.
use serde_json::{Value, json};

struct Slot {
    order: usize,
    row: Value,
    bytes: Vec<u8>,
    stock_bypass: Option<bool>,
    reason: String,
}

impl Slot {
    fn bypassed(&self) -> bool {
        self.stock_bypass.unwrap_or(self.row["bypassed"] == true)
    }
}

fn same_chain(a: &Value, b: &Value) -> bool {
    a["track"] == b["track"]
        && a["chain"].as_str().unwrap_or("playback") == b["chain"].as_str().unwrap_or("playback")
}

#[derive(Default)]
pub(super) struct Missing(Vec<Slot>);

/// A displayed effect number includes offline slots. Native hosts only know
/// about the live processors. Compute both indices before a move and commit
/// the offline ordinals only if the native mutation succeeds.
pub(super) struct Edit {
    pub(super) request: Value,
    positions: Vec<(u64, usize)>,
}

impl Edit {
    pub(super) fn plan(mut status: Value, q: &Value) -> Result<Self, String> {
        let rows = status["inserts"].as_array_mut().ok_or("No insert host")?;
        rows.retain(|p| p["plugin_id"] != "Metronome");
        let index = rows
            .iter()
            .position(|p| p["id"] == q["id"])
            .ok_or("Unknown insert")?;
        let mut item = rows.remove(index);
        let mut request = q.clone();
        if q["op"] != "remove" {
            if item["instrument"] == true {
                return Err("The instrument stays ahead of its effects".into());
            }
            let target = if q["op"] == "move" {
                let prior = rows[..index]
                    .iter()
                    .filter(|p| same_chain(&item, p) && p["instrument"] != true)
                    .count();
                if q["direction"].as_i64().ok_or("Missing direction")? < 0 {
                    prior.saturating_sub(1)
                } else {
                    prior + 1
                }
            } else {
                if q["op"] == "transfer" {
                    item["chain"] = q["chain"].clone();
                }
                q["index"].as_u64().ok_or("Missing effect index")? as usize
            };
            let mut native = 0usize;
            let mut at = rows.len();
            for (n, (i, p)) in rows
                .iter()
                .enumerate()
                .filter(|(_, p)| same_chain(&item, p) && p["instrument"] != true)
                .enumerate()
            {
                if n == target {
                    at = i;
                    break;
                }
                if p["offline_placeholder"] != true {
                    native += 1;
                }
            }
            rows.insert(at, item);
            if request["op"] == "move" {
                request["op"] = json!("reorder");
            }
            request["index"] = json!(native);
        }
        let positions = rows
            .iter()
            .enumerate()
            .filter(|(_, p)| p["offline_placeholder"] == true)
            .filter_map(|(i, p)| {
                Some((
                    p["id"].as_u64()?,
                    rows[..i]
                        .iter()
                        .filter(|other| same_chain(p, other))
                        .count(),
                ))
            })
            .collect();
        Ok(Self { request, positions })
    }

    pub(super) fn commit(self, missing: &mut Missing) {
        for (id, order) in self.positions {
            if let Some(slot) = missing.0.iter_mut().find(|s| s.row["id"] == id) {
                slot.order = order;
            }
        }
    }
}

impl Missing {
    pub(super) fn instrument_added(&mut self, row: &Value) {
        for slot in self.0.iter_mut().filter(|s| same_chain(&s.row, row)) {
            slot.order += 1;
        }
    }
    pub(super) fn any(&self) -> bool {
        !self.0.is_empty()
    }

    pub(super) fn has(
        &self,
        track: &str,
        chain: &str,
        instrument_only: bool,
        active_only: bool,
    ) -> bool {
        self.0.iter().any(|slot| {
            let r = &slot.row;
            r["track"] == track
                && r["chain"].as_str().unwrap_or("playback") == chain
                && (r["instrument"] == true
                    || (!instrument_only && (!active_only || !slot.bypassed())))
        })
    }

    pub(super) fn contains(&self, id: u64) -> bool {
        self.0.iter().any(|s| s.row["id"] == id)
    }

    pub(super) fn get(&self, id: u64) -> Option<Value> {
        let slot = self.0.iter().find(|s| s.row["id"] == id)?;
        let mut row = slot.row.clone();
        row["saved_state"] = json!(slot.bytes);
        Some(row)
    }

    pub(super) fn keep(
        &mut self,
        order: usize,
        mut row: Value,
        reason: String,
    ) -> Result<(), String> {
        // Keep only packed bytes while the project is open. Leaving a 16 MiB
        // sample bank as one serde_json::Value per byte takes hundreds of MiB.
        let bytes: Vec<u8> =
            serde_json::from_value(row["saved_state"].take()).map_err(|e| e.to_string())?;
        // Stock bypass can be automated temporarily. Keep the original row
        // untouched for save, but use authored settings to mute or pass audio.
        #[derive(serde::Deserialize)]
        struct Settings {
            bypassed: bool,
        }
        let stock_bypass = if row["stock"] == true {
            serde_json::from_slice::<Settings>(&bytes)
                .ok()
                .map(|s| s.bypassed)
        } else {
            None
        };
        // Keep the ordinal local to the chain. The native host may group
        // instruments first or interleave effects belonging to other lanes.
        let index = self
            .0
            .iter()
            .position(|s| same_chain(&s.row, &row) && s.order >= order)
            .unwrap_or(self.0.len());
        for slot in self
            .0
            .iter_mut()
            .skip(index)
            .filter(|s| same_chain(&s.row, &row))
        {
            slot.order += 1;
        }
        self.0.insert(
            index,
            Slot {
                order,
                row,
                bytes,
                stock_bypass,
                reason,
            },
        );
        Ok(())
    }

    pub(super) fn status(&self, mut status: Value) -> Value {
        if self.0.is_empty() {
            return status;
        }
        let Some(rows) = status["inserts"].as_array_mut() else {
            return status;
        };
        for slot in &self.0 {
            let mut r = json!({"available":false,"editor_open":false,"latency_frames":0,
                "unavailable_reason":slot.reason,"offline_placeholder":true});
            for key in [
                "id",
                "track",
                "chain",
                "name",
                "plugin_id",
                "instrument",
                "stock",
                "format",
                "bypassed",
            ] {
                if let Some(v) = slot.row.get(key) {
                    r[key] = v.clone();
                }
            }
            r["bypassed"] = json!(slot.bypassed());
            let mut positions = rows
                .iter()
                .enumerate()
                .filter(|(_, p)| same_chain(p, &r) && p["plugin_id"] != "Metronome");
            let index = positions
                .nth(slot.order)
                .map(|(i, _)| i)
                .unwrap_or_else(|| {
                    rows.iter()
                        .rposition(|p| same_chain(p, &r))
                        .map_or(rows.len(), |i| i + 1)
                });
            rows.insert(index, r);
        }
        status["missing_insert_count"] = json!(self.0.len());
        status
    }

    pub(super) fn command(&mut self, q: &Value) -> Result<Option<Value>, String> {
        let Some(index) = self.0.iter().position(|s| s.row["id"] == q["id"]) else {
            return Ok(None);
        };
        match q["op"].as_str() {
            Some("remove") => {
                let removed = self.0.remove(index);
                for s in self
                    .0
                    .iter_mut()
                    .skip(index)
                    .filter(|s| same_chain(&s.row, &removed.row))
                {
                    s.order = s.order.saturating_sub(1);
                }
            }
            Some("hide") => {}
            Some("save") => return Ok(Some(json!({"state":self.0[index].bytes}))),
            Some("bypass")
                if self.0[index].row["instrument"] != true
                    && self.0[index].row["stock"] != true =>
            {
                self.0[index].row["bypassed"] =
                    json!(q["value"].as_bool().ok_or("Missing bypass state")?);
            }
            _ => {
                return Err(format!(
                    "{} is offline. Restore it and reopen this session. {}",
                    self.0[index].row["name"].as_str().unwrap_or("Plug-in"),
                    self.0[index].reason
                ));
            }
        }
        Ok(Some(Value::Null))
    }
}

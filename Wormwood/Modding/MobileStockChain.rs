//! iOS renders Mirror stock processors locally. Unsupported desktop inserts
//! keep their original identity, order and opaque state across mobile edits.
use super::stock_host::{self, Device};
use serde_json::{Value, json};
use std::path::Path;

pub(crate) struct Row {
    pub meta: Value,
    pub device: Option<Device>,
    dry: Vec<[f32; 2]>,
    dry_position: usize,
}
impl Row {
    fn status(&self) -> Value {
        let mut row = json!({});
        for key in [
            "id",
            "track",
            "chain",
            "name",
            "instrument",
            "stock",
            "format",
            "bypassed",
            "plugin_id",
            "owner_kind",
        ] {
            if let Some(value) = self.meta.get(key) {
                row[key] = value.clone();
            }
        }
        if let Some(d) = &self.device {
            row["inline"] = json!("mirror-stock");
            row["inline_parameters"] = d.parameters();
            row["bypassed"] = json!(d.bypass);
            row["latency_frames"] = json!(d.latency());
        } else {
            row["remote"] = json!(true);
            row["available"] = json!(false);
            row["unavailable_reason"] = json!("Requires its desktop host or enabled mod");
        }
        row
    }
}
pub(crate) struct Chain {
    pub rows: Vec<Row>,
    next: u64,
    rate: u32,
}
impl Default for Chain {
    fn default() -> Self {
        Self {
            rows: vec![],
            next: 1,
            rate: 48000,
        }
    }
}
impl Chain {
    pub fn status(&self) -> Value {
        json!({"available":true,"scanned":true,"inserts":self.rows.iter().map(Row::status).collect::<Vec<_>>(),"catalog":stock_host::catalog()})
    }
    fn identify(&self, q: &Value) -> Result<usize, String> {
        self.rows
            .iter()
            .position(|r| r.meta["id"] == q["id"])
            .ok_or("Unknown stock insert".into())
    }
    pub fn load_project(&mut self, rows: Vec<Value>, rate: u32) -> Result<(), String> {
        let mut next = Self {
            rate,
            ..Default::default()
        };
        let catalog = stock_host::catalog();
        for mut meta in rows {
            let id = meta["id"].as_u64().ok_or("Invalid insert id")?;
            next.next = next.next.max(id + 1);
            let mut device = None;
            if meta["format"] == "Stock" && catalog.iter().any(|d| d["stock"] == meta["plugin_id"])
            {
                let mut d = Device::new(meta["plugin_id"].as_str().unwrap(), rate)?;
                d.restore(
                    &serde_json::from_value::<Vec<u8>>(meta["saved_state"].clone())
                        .map_err(|e| e.to_string())?,
                )?;
                meta.as_object_mut().unwrap().remove("saved_state");
                device = Some(d);
            }
            let latency = device.as_ref().map_or(0, Device::latency);
            next.rows.push(Row {
                meta,
                device,
                dry: vec![[0.; 2]; latency],
                dry_position: 0,
            });
        }
        *self = next;
        Ok(())
    }
    pub fn unavailable(&self, track: &str, chain: &str) -> bool {
        self.rows.iter().any(|r| {
            r.device.is_none()
                && r.meta["track"] == track
                && r.meta["chain"].as_str().unwrap_or("playback") == chain
                && (r.meta["bypassed"] != true || r.meta["instrument"] == true)
        })
    }
    pub fn process(
        &mut self,
        track: &str,
        chain: &str,
        rate: u32,
        pcm: &mut [[f32; 2]],
        held: &[f32; 128],
        reset: bool,
    ) -> Result<(), String> {
        if self.rows.is_empty() {
            return Ok(());
        }
        for row in self.rows.iter_mut().filter(|r| {
            r.meta["track"] == track && r.meta["chain"].as_str().unwrap_or("playback") == chain
        }) {
            let Some(d) = &mut row.device else {
                continue;
            };
            if self.rate != rate {
                return Err("Prepare the stock processor sample rate before rendering".into());
            }
            if reset {
                d.reset()?;
                row.dry.fill([0.; 2]);
                row.dry_position = 0;
            }
            let muted = row.meta["instrument"] == true && d.bypass;
            for chunk in pcm.chunks_mut(2048) {
                let mut dry = [[0f32; 2]; 2048];
                for (i, frame) in chunk.iter().enumerate() {
                    if row.dry.is_empty() {
                        dry[i] = *frame;
                    } else {
                        dry[i] = std::mem::replace(&mut row.dry[row.dry_position], *frame);
                        row.dry_position = (row.dry_position + 1) % row.dry.len();
                    }
                }
                d.process(chunk, held)?;
                if muted {
                    chunk.fill([0.; 2]);
                } else if d.bypass {
                    chunk.copy_from_slice(&dry[..chunk.len()]);
                }
            }
        }
        Ok(())
    }
    pub fn command(&mut self, q: &Value) -> Result<Value, String> {
        let op = q["op"].as_str().ok_or("Missing stock operation")?;
        match op {
            "scan" | "status" | "tick" | "hide" | "browser_preview_cancel" => {}
            "prepare_rate" => {
                let rate = q["sample_rate"]
                    .as_u64()
                    .filter(|r| (8000..=192000).contains(r))
                    .ok_or("Invalid stock sample rate")? as u32;
                if rate != self.rate {
                    // Prepare all replacements before changing the live graph.
                    let mut prepared = vec![];
                    for (index, row) in self.rows.iter_mut().enumerate() {
                        if let Some(d) = &mut row.device {
                            let mut candidate =
                                Device::new(row.meta["plugin_id"].as_str().unwrap(), rate)?;
                            candidate.restore(&d.save()?)?;
                            prepared.push((index, candidate));
                        }
                    }
                    for (i, d) in prepared {
                        let row = &mut self.rows[i];
                        row.dry = vec![[0.; 2]; d.latency()];
                        row.dry_position = 0;
                        row.device = Some(d);
                    }
                    self.rate = rate;
                }
            }
            "add" => {
                let catalog = stock_host::catalog();
                let def = catalog
                    .iter()
                    .find(|c| c["stock"] == q["stock"])
                    .ok_or("Stock effect is not selected in this instance")?;
                let track = q["track"].as_str().ok_or("Missing insert track")?;
                let kind = q["track_kind"].as_str().ok_or("Missing owner type")?;
                let chain = q["chain"].as_str().unwrap_or("playback");
                let instrument = def["instrument"] == true;
                if !matches!(kind, "audio" | "midi" | "mix" | "channel")
                    || !matches!(chain, "preamp" | "playback")
                    || (instrument && kind != "midi")
                    || (chain == "preamp" && (kind != "audio" || instrument))
                {
                    return Err("Invalid stock effect owner".into());
                }
                if let Some(rate) = q["sample_rate"].as_u64() {
                    self.command(&json!({"op":"prepare_rate","sample_rate":rate}))?;
                }
                if self.rows.len() >= 128 {
                    return Err("Too many inserts".into());
                }
                let device = Device::new(q["stock"].as_str().unwrap(), self.rate)?;
                let mut meta = def.clone();
                meta["stock"] = json!(true);
                meta["track"] = json!(track);
                meta["chain"] = json!(chain);
                let id = q["restore_id"].as_u64().unwrap_or(self.next);
                if id == 0
                    || id >= 9_007_199_254_740_991
                    || self.rows.iter().any(|r| r.meta["id"] == id)
                {
                    return Err("Duplicate or invalid insert ID".into());
                }
                meta["id"] = json!(id);
                self.next = self.next.max(id + 1);
                let latency = device.latency();
                let row = Row {
                    meta,
                    device: Some(device),
                    dry: vec![[0.; 2]; latency],
                    dry_position: 0,
                };
                if instrument {
                    if let Some(i) = self
                        .rows
                        .iter()
                        .position(|r| r.meta["track"] == track && r.meta["instrument"] == true)
                    {
                        if self.rows[i].device.is_none() {
                            return Err("Remove the unavailable instrument on desktop first".into());
                        }
                        self.rows[i] = row;
                    } else {
                        let at = self
                            .rows
                            .iter()
                            .position(|r| r.meta["track"] == track)
                            .unwrap_or(self.rows.len());
                        self.rows.insert(at, row);
                    }
                } else {
                    self.rows.push(row);
                }
            }
            "automation_catalog" => {
                return Ok(
                    json!({"devices":self.rows.iter().filter(|r|r.device.is_some()&&r.meta["chain"]!="preamp").map(|r|{
                    let mut row=r.status();row["parameters"]=row["inline_parameters"].clone();row["label"]=row["name"].clone();row
                }).collect::<Vec<_>>() }),
                );
            }
            _ => {
                let index = self.identify(q)?;
                let row = &mut self.rows[index];
                if op == "save" && row.device.is_none() {
                    return Ok(json!({"state":row.meta["saved_state"]}));
                }
                let d = row
                    .device
                    .as_mut()
                    .ok_or("Requires the desktop plug-in host or enabled mod")?;
                match op {
                    "save" | "save_preset" => return Ok(json!({"state":d.save()?})),
                    "restore" => d.restore(
                        &serde_json::from_value::<Vec<u8>>(q["state"].clone())
                            .map_err(|e| e.to_string())?,
                    )?,
                    "bypass" => d.bypass = q["value"].as_bool().ok_or("Invalid bypass")?,
                    "parameter" => d.set(
                        q["parameter"].as_u64().ok_or("Invalid parameter")? as u32,
                        q["value"].as_f64().ok_or("Invalid value")?,
                        true,
                    )?,
                    "load_deck" => d.sample(
                        q["deck"].as_u64().ok_or("Missing deck")? as usize,
                        Path::new(q["path"].as_str().ok_or("Missing path")?),
                    )?,
                    "remove" => {
                        self.rows.remove(index);
                    }
                    "reorder" | "transfer" | "move" => {
                        if row.meta["instrument"] == true {
                            return Err("The instrument stays first".into());
                        }
                        if op == "transfer" {
                            let chain = q["chain"]
                                .as_str()
                                .filter(|c| matches!(*c, "preamp" | "playback"))
                                .ok_or("Invalid chain")?;
                            if q["track_kind"] != "audio" {
                                return Err("Only audio tracks have a preamp".into());
                            }
                            row.meta["chain"] = json!(chain);
                        }
                        let track = row.meta["track"].clone();
                        let chain = row.meta["chain"].clone();
                        let positions: Vec<_> = self
                            .rows
                            .iter()
                            .enumerate()
                            .filter(|(_, r)| {
                                r.meta["track"] == track
                                    && r.meta["chain"] == chain
                                    && r.meta["instrument"] != true
                            })
                            .map(|(i, _)| i)
                            .collect();
                        let mut at = positions.iter().position(|i| *i == index).unwrap();
                        let to = if op == "move" {
                            if q["direction"].as_i64().unwrap_or(1) < 0 {
                                at.saturating_sub(1)
                            } else {
                                at + 1
                            }
                        } else {
                            q["index"].as_u64().unwrap_or(0) as usize
                        }
                        .min(positions.len() - 1);
                        while at != to {
                            let next = if at < to { at + 1 } else { at - 1 };
                            self.rows.swap(positions[at], positions[next]);
                            at = next;
                        }
                    }
                    _ => return Err(format!("Unsupported stock command {op}")),
                }
            }
        }
        Ok(self.status())
    }
}

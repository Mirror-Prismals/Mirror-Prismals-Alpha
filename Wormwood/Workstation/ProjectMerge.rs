//! Three-way review of saved phone and desktop projects. Unchanged subtrees,
//! embedded PCM and opaque plug-in records keep their exact serialized values.
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::collections::{BTreeMap, BTreeSet};

const LIMIT: usize = 64 * 1024 * 1024;
const STRUCTURE: &[&str] = &[
    "tracks", "track_order", "clips", "clip_order", "sources", "buses", "playlists",
    "treatments", "warp", "drums", "drum_instances", "plugins", "frozen",
];
type Object<'a> = BTreeMap<String, &'a RawValue>;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Side { Phone, Desktop }

#[derive(Default, Deserialize)]
pub(super) struct Request {
    #[serde(default)]
    pub(super) choices: BTreeMap<String, Side>,
    #[serde(default)]
    pub(super) keep_phone: bool,
}

#[derive(Serialize)]
pub(super) struct Conflict {
    path: String,
    label: String,
    phone: String,
    desktop: String,
    chosen: Option<Side>,
}

#[derive(Default, Serialize)]
pub(super) struct Plan {
    ready: bool,
    phone_allowed: bool,
    notice: Option<String>,
    conflicts: Vec<Conflict>,
    #[serde(skip)]
    pub(super) project: Option<Vec<u8>>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Part<'a> {
    Raw(&'a RawValue),
    Object(BTreeMap<String, Part<'a>>),
}

fn parse(bytes: &[u8]) -> Result<Object<'_>, String> {
    if bytes.len() > LIMIT { return Err("Project exceeds the sync size limit.".into()); }
    let doc: Object<'_> = serde_json::from_slice(bytes).map_err(|_| "The saved project could not be read.")?;
    if doc.get("version").map(|v| v.get()) != Some("1") {
        return Err("This project version cannot be merged.".into());
    }
    Ok(doc)
}

fn equal(left: Option<&RawValue>, right: Option<&RawValue>) -> bool {
    left.map(RawValue::get) == right.map(RawValue::get)
}

fn object(value: Option<&RawValue>) -> Option<Object<'_>> {
    let value = value?.get();
    if value.starts_with('{') { serde_json::from_str(value).ok() } else { None }
}

fn summary(value: Option<&RawValue>) -> String {
    let Some(value) = value else { return "Removed".into(); };
    let raw = value.get();
    if raw.starts_with('{') {
        let fields = object(Some(value)).unwrap_or_default();
        if let Some(name) = fields.get("name").and_then(|n| serde_json::from_str::<String>(n.get()).ok()) {
            return name.chars().take(105).collect();
        }
        return "Edited item".into();
    }
    if raw.starts_with('[') { return if raw == "[]" { "Empty list" } else { "Edited list" }.into(); }
    if raw.len() <= 512 {
        if let Ok(text) = serde_json::from_str::<String>(raw) { return text.chars().take(105).collect(); }
    }
    raw.chars().take(105).collect()
}

fn previews(path: &str, phone: Option<&RawValue>, desktop: Option<&RawValue>) -> (String, String) {
    if path.ends_with("/notes") {
        fn notes(raw: &RawValue) -> Option<Vec<&RawValue>> {
            serde_json::from_str(raw.get()).ok()
        }
        if let (Some(phone_notes), Some(mac_notes)) = (phone.and_then(notes), desktop.and_then(notes)) {
            let changed = phone_notes.iter().zip(&mac_notes).take_while(|(a, b)| a.get() == b.get()).count();
            let describe = |notes: &[&RawValue]| {
                let Some(note) = notes.get(changed).and_then(|raw| object(Some(raw))) else {
                    return format!("{} notes", notes.len());
                };
                let pitch = note.get("pitch").map_or("?", |v| v.get());
                let start = note.get("quarter").map_or("?", |v| v.get());
                let length = note.get("length").map_or("?", |v| v.get());
                format!("Note {} · pitch {pitch}, beat {start}, length {length}", changed + 1)
            };
            return (describe(&phone_notes), describe(&mac_notes));
        }
    }
    (summary(phone), summary(desktop))
}

fn label(path: &str, phone: &Object<'_>, desktop: &Object<'_>) -> String {
    let fields = path.trim_start_matches('/').split('/').map(|key|
        key.replace("~1", "/").replace("~0", "~")).collect::<Vec<_>>();
    if let [section, id, rest @ ..] = fields.as_slice() {
        if section == "tracks" || section == "clips" {
            let name = [phone, desktop].into_iter().find_map(|branch| {
                let items = object(branch.get(section).copied())?;
                let item = object(items.get(id).copied())?;
                item.get("name").and_then(|v| serde_json::from_str::<String>(v.get()).ok())
            }).unwrap_or_else(|| if section == "tracks" { format!("Track {id}") } else { format!("Clip {id}") });
            if rest.is_empty() { return name.chars().take(120).collect(); }
            return format!("{name} · {}", rest.join(" / ").replace('_', " ")).chars().take(120).collect();
        }
    }
    fields.join(" / ").replace('_', " ").chars().take(120).collect()
}

struct Review<'a> {
    choices: &'a BTreeMap<String, Side>,
    phone: &'a Object<'a>,
    desktop: &'a Object<'a>,
    conflicts: Vec<Conflict>,
}

impl Review<'_> {
    fn fields<'data>(
        &mut self, base: &Object<'data>, phone: &Object<'data>, desktop: &Object<'data>,
        parent: &str, depth: u32,
    ) -> Result<BTreeMap<String, Part<'data>>, ()> {
        let mut result = BTreeMap::new();
        for key in base.keys().chain(phone.keys()).chain(desktop.keys()).collect::<BTreeSet<_>>() {
            let path = format!("{parent}/{}", key.replace('~', "~0").replace('/', "~1"));
            let merged = self.value(base.get(key).copied(), phone.get(key).copied(), desktop.get(key).copied(), path, depth)?;
            if let Some(value) = merged { result.insert(key.clone(), value); }
        }
        Ok(result)
    }

    fn value<'data>(
        &mut self, base: Option<&'data RawValue>, phone: Option<&'data RawValue>, desktop: Option<&'data RawValue>,
        path: String, depth: u32,
    ) -> Result<Option<Part<'data>>, ()> {
        if equal(phone, desktop) || equal(base, desktop) { return Ok(phone.map(Part::Raw)); }
        if equal(base, phone) { return Ok(desktop.map(Part::Raw)); }
        // Source records stay intact, including their PCM and sample settings.
        // Arrays are also kept intact, as in the browser's project review.
        if depth < 32 && !path.starts_with("/sources/") {
            if let (Some(base), Some(phone), Some(desktop)) = (object(base), object(phone), object(desktop)) {
                return self.fields(&base, &phone, &desktop, &path, depth + 1).map(Part::Object).map(Some);
            }
        }
        if self.conflicts.len() >= 128 { return Err(()); }
        let choice = self.choices.get(&path).copied();
        let (phone_preview, mac_preview) = previews(&path, phone, desktop);
        self.conflicts.push(Conflict {
            label: label(&path, self.phone, self.desktop), path,
            phone: phone_preview, desktop: mac_preview, chosen: choice,
        });
        Ok(if matches!(choice, Some(Side::Desktop)) { desktop } else { phone }.map(Part::Raw))
    }
}

fn encode(value: &impl Serialize, validate: impl FnOnce(&[u8]) -> bool) -> Option<Vec<u8>> {
    let bytes = serde_json::to_vec(value).ok()?;
    if bytes.len() <= LIMIT && validate(&bytes) { Some(bytes) } else { None }
}

pub(super) fn plan(
    ancestor: Option<&[u8]>, phone: &[u8], desktop: &[u8], request: &Request,
    validate: impl FnOnce(&[u8]) -> bool,
) -> Result<Plan, String> {
    let phone = parse(phone)?;
    let desktop = parse(desktop)?;
    let base = ancestor.and_then(|bytes| parse(bytes).ok());
    let mut plan = Plan {
        // The phone cannot author desktop plug-ins. If the Mac changed a
        // plug-in since the pull, preserve that exact state in any upload.
        phone_allowed: equal(phone.get("plugins").copied(),
            base.as_ref().unwrap_or(&desktop).get("plugins").copied()),
        ..Plan::default()
    };
    if !plan.phone_allowed {
        plan.notice = Some("The phone copy has different desktop plug-in data. You can use the Mac version and keep a backup of the phone copy.".into());
        return Ok(plan);
    }
    if request.keep_phone {
        let mut selected = phone;
        if let Some(plugins) = desktop.get("plugins") { selected.insert("plugins".into(), *plugins); }
        plan.project = encode(&selected, validate);
        plan.ready = plan.project.is_some();
        if !plan.ready { plan.notice = Some("The phone version cannot be combined with the current Mac plug-ins. Both versions are kept.".into()); }
        return Ok(plan);
    }
    let Some(base) = base else {
        plan.notice = Some("This copy has no common starting revision saved. Choose a complete version to continue.".into());
        return Ok(plan);
    };
    let changed = |branch: &Object<'_>, field: &str| !equal(base.get(field).copied(), branch.get(field).copied());
    if !equal(phone.get("zero").copied(), desktop.get("zero").copied())
        && ((changed(&phone, "zero") && STRUCTURE.iter().any(|field| changed(&desktop, field)))
            || (changed(&desktop, "zero") && STRUCTURE.iter().any(|field| changed(&phone, field))))
    {
        plan.notice = Some("Moving the timeline origin and editing the arrangement need to stay together. Choose a complete version.".into());
        return Ok(plan);
    }
    let mut review = Review { choices: &request.choices, phone: &phone, desktop: &desktop, conflicts: Vec::new() };
    let mut merged = match review.fields(&base, &phone, &desktop, "", 0) {
        Ok(merged) => merged,
        Err(()) => {
            plan.notice = Some("There are too many individual conflicts to review. Choose a complete version.".into());
            return Ok(plan);
        }
    };
    if let Some(plugins) = desktop.get("plugins") { merged.insert("plugins".into(), Part::Raw(plugins)); }
    plan.conflicts = review.conflicts;
    if plan.conflicts.iter().all(|item| item.chosen.is_some()) {
        plan.project = encode(&merged, validate);
        plan.ready = plan.project.is_some();
        if !plan.ready {
            plan.notice = Some("These choices would break related project data. Change your choices or keep one complete version.".into());
        }
    }
    Ok(plan)
}

impl Plan {
    pub(super) fn failure(notice: String) -> Self {
        Self { notice: Some(notice), ..Self::default() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn base() -> Value {
        json!({
            "version":1,"zero":0.0,
            "tracks":{"a":{"id":"a","name":"Keys","gain":1.0,"mute":false}},
            "track_order":["a"],"clips":{"c":{"track":"a","start":1.0}},
            "clip_order":["c"],"sources":{},
            "plugins":[{"id":1,"saved_state":[0,17,255],"state":{"gain":1.0}}]
        })
    }

    fn review(base: Option<&Value>, phone: &Value, desktop: &Value, request: &Request) -> Plan {
        let input = base.map(|b| serde_json::to_vec(b).unwrap());
        plan(input.as_deref(), &serde_json::to_vec(phone).unwrap(), &serde_json::to_vec(desktop).unwrap(),
            request, |bytes| {
                let v: Value = serde_json::from_slice(bytes).unwrap();
                v["clips"].as_object().unwrap().values().all(|clip| v["tracks"].get(clip["track"].as_str().unwrap()).is_some())
            }).unwrap()
    }

    #[test]
    fn independent_edits_keep_the_mac_plugin_records_exactly() {
        let original = base();
        let mut phone = original.clone();
        phone["clips"]["c"]["start"] = json!(2.0);
        let mut mac = original.clone();
        mac["tracks"]["a"]["gain"] = json!(0.8);
        mac["plugins"][0]["state"]["gain"] = json!(2.0);
        let result = review(Some(&original), &phone, &mac, &Request::default());
        assert!(result.ready && result.conflicts.is_empty());
        let bytes = result.project.unwrap();
        let merged: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(merged["clips"]["c"]["start"], json!(2.0));
        assert_eq!(merged["tracks"]["a"]["gain"], json!(0.8));
        assert_eq!(merged["plugins"], mac["plugins"]);
        assert!(std::str::from_utf8(&bytes).unwrap().contains("\"state\":{\"gain\":2.0}"));
    }

    #[test]
    fn overlapping_edit_requires_choice_without_losing_other_changes() {
        let original = base();
        let mut phone = original.clone();
        let mut mac = original.clone();
        phone["tracks"]["a"]["gain"] = json!(0.6);
        phone["tracks"]["a"]["mute"] = json!(true);
        mac["tracks"]["a"]["gain"] = json!(0.8);
        let result = review(Some(&original), &phone, &mac, &Request::default());
        assert!(!result.ready && result.project.is_none());
        assert_eq!(result.conflicts.len(), 1);
        assert_eq!(result.conflicts[0].label, "Keys · gain");
        for (side, gain) in [(Side::Phone, json!(0.6)), (Side::Desktop, json!(0.8))] {
            let request = Request { choices: BTreeMap::from([("/tracks/a/gain".into(), side)]), ..Request::default() };
            let result = review(Some(&original), &phone, &mac, &request);
            let merged: Value = serde_json::from_slice(&result.project.unwrap()).unwrap();
            assert_eq!(merged["tracks"]["a"]["gain"], gain);
            assert_eq!(merged["tracks"]["a"]["mute"], true);
        }
    }

    #[test]
    fn related_data_needs_an_intact_branch() {
        let original = base();
        let mut phone = original.clone();
        phone["tracks"] = json!({});
        phone["track_order"] = json!([]);
        phone["clips"] = json!({});
        phone["clip_order"] = json!([]);
        let mut mac = original.clone();
        mac["clips"]["c"]["start"] = json!(3.0);
        let request = Request { choices: BTreeMap::from([("/clips/c".into(), Side::Desktop)]), ..Request::default() };
        let result = review(Some(&original), &phone, &mac, &request);
        assert!(!result.ready);
        assert!(result.notice.unwrap().contains("related project data"));
        let result = review(Some(&original), &phone, &mac, &Request { keep_phone: true, ..Request::default() });
        assert!(result.ready);
    }

    #[test]
    fn edited_phone_plugins_and_missing_ancestor_fail_closed() {
        let original = base();
        let mut phone = original.clone();
        phone["plugins"] = json!([]);
        let result = review(Some(&original), &phone, &original, &Request::default());
        assert!(!result.phone_allowed && result.project.is_none());
        let result = review(None, &original, &original, &Request::default());
        assert!(result.phone_allowed && result.project.is_none());
        assert!(result.notice.unwrap().contains("common starting revision"));
    }

    #[test]
    fn timeline_rebase_and_arrangement_edit_stay_together() {
        let original = base();
        let mut phone = original.clone();
        phone["zero"] = json!(4.0);
        let mut mac = original.clone();
        mac["clips"]["c"]["start"] = json!(3.0);
        let result = review(Some(&original), &phone, &mac, &Request::default());
        assert!(result.project.is_none());
        assert!(result.notice.unwrap().contains("timeline origin"));
    }
}

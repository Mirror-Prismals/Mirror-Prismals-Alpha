//! Native stock rack used beside the isolated Windows DLL workers. The
//! owning Host serializes control, stage, and processing calls. A returned
//! JSON pointer is copied before the next call can invalidate it.
use serde_json::{Value, json};
use std::ffi::{CStr, CString, c_char, c_void};
unsafe extern "C" {
    fn ww_portable_new(id: *const c_char) -> *mut c_void;
    fn ww_portable_drop(device: *mut c_void);
    fn ww_portable_command(device: *mut c_void, cmd: *const c_char, rate: f64) -> *const c_char;
    fn ww_portable_process(
        device: *mut c_void,
        pcm: *mut f32,
        n: usize,
        rate: f64,
        reset: bool,
    ) -> bool;
    fn ww_portable_automate(device:*mut c_void, id:u32, value:f64, rate:f64)->bool;
    fn ww_portable_reset_automation(device:*mut c_void);
    fn ww_portable_stage(device: *mut c_void, pcm: *const f32, n: i32) -> bool;
}
pub(super) struct Device(*mut c_void);
// The shared host owns an empty Windows rack even in a browser. WASI
// cannot construct native devices or import their C++ destructor.
#[cfg(not(target_arch="wasm32"))]
impl Drop for Device {
    fn drop(&mut self) {
        unsafe { ww_portable_drop(self.0) }
    }
}
impl Device {
    pub fn new(id: &str) -> Result<Self, String> {
        let key = CString::new(id).map_err(|e| e.to_string())?;
        let ptr = unsafe { ww_portable_new(key.as_ptr()) };
        if ptr.is_null() {
            return Err("Cannot initialize stock device".into());
        }
        Ok(Self(ptr))
    }
    pub fn control(&self, q: &Value, rate: u32) -> Result<Value, String> {
        let cmd = CString::new(q.to_string()).map_err(|e| e.to_string())?;
        let reply = unsafe { ww_portable_command(self.0, cmd.as_ptr(), rate as f64) };
        if reply.is_null() {
            return Err("Stock device rejected command".into());
        }
        serde_json::from_slice(unsafe { CStr::from_ptr(reply) }.to_bytes())
            .map_err(|e| e.to_string())
    }
    pub fn process(&mut self, pcm: &mut [[f32; 2]], rate: u32, reset: bool) -> Result<(), String> {
        if unsafe {
            ww_portable_process(
                self.0,
                pcm.as_mut_ptr().cast(),
                pcm.len(),
                rate as f64,
                reset,
            )
        } {
            Ok(())
        } else {
            Err("Stock processing failed".into())
        }
    }
    pub fn automate(&mut self,id:u32,value:f64,rate:u32)->Result<(),String>{
        if unsafe {ww_portable_automate(self.0,id,value,rate as f64)} {
            Ok(())
        } else {
            Err("Invalid stock automation target".into())
        }
    }
    pub fn reset_automation(&mut self){
        unsafe {ww_portable_reset_automation(self.0)}
    }
    pub fn stage(&mut self, pcm: &[[f32; 2]]) -> Result<(), String> {
        let peaks: Vec<_> = pcm.iter().map(|s| s[0].abs().max(s[1].abs())).collect();
        if unsafe {
            ww_portable_stage(
                self.0,
                peaks.as_ptr(),
                i32::try_from(peaks.len()).map_err(|_| "Invalid sidechain length")?,
            )
        } {
            Ok(())
        } else {
            Err("Cannot stage sidechain".into())
        }
    }
}
pub(super) const CATALOG: [(&str, &str); 5] = [
    ("BalancePan", "Balance / Pan"),
    ("Sidechain", "Sidechain"),
    ("Tuner", "Tuner"),
    ("LShaping", "U Shaping EQ"),
    ("VuMeter", "VU Meter"),
];
pub(super) fn catalog() -> impl Iterator<Item = Value> {
    CATALOG
        .into_iter()
        .map(|(id, name)| json!({"stock":id,"name":name,"format":"Stock","instrument":false}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn automation_latency_uses_only_preceding_active_inserts_on_the_same_lane() {
        let mut host = super::super::Host::default();
        for (track, frames) in [("a", 64), ("b", 1024), ("a", 32), ("a", 128)] {
            host.command(&json!({"op":"add","track":track,"stock":"BalancePan"})).unwrap();
            // Simulate delayed effects without relying on a vendor DLL.
            host.inserts.last_mut().unwrap().row["latency_frames"] = json!(frames);
        }
        let target = host.inserts[3].row["id"].as_u64().unwrap();
        assert_eq!(host.latency_before_insert(target), 96);
        host.inserts[0].row["bypassed"] = json!(true);
        assert_eq!(host.latency_before_insert(target), 32);
        assert_eq!(host.latency("a", "playback"), 160);
        assert_eq!(host.latency_before_insert(u64::MAX), 0);
    }

    #[test]
    fn stock_eq_cc_uses_authored_controls_for_recording_and_save() {
        let mut h=super::super::Host::default();
        let insert=h.command(&json!({"op":"add","track":"a","stock":"LShaping","sample_rate":48000})).unwrap();
        let id=insert["insert"].as_u64().unwrap();
        let catalog=h.automation_catalog();
        let params=catalog["devices"][0]["parameters"].as_array().unwrap();
        assert_eq!(params.len(),6);
        assert_eq!(params[1]["label"],"LOW HZ");
        h.command(&json!({"op":"stock_parameter","id":id,"parameter":"gain_db","value":-12.})).unwrap();
        assert_eq!(h.read_automation(id,0),Some(0.25));
        h.automate(id,0,0.75).unwrap();
        assert_eq!(h.status()["inserts"][0]["state"]["gain_db"],12.);
        assert_eq!(h.read_automation(id,0),Some(0.25));
        let saved=h.command(&json!({"op":"save","id":id})).unwrap();
        let bytes:Vec<u8>=serde_json::from_value(saved["state"].clone()).unwrap();
        assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap()["gain_db"],-12.);
        h.reset_stock_automation("a");
        assert_eq!(h.status()["inserts"][0]["state"]["gain_db"],-12.);
        for param in 1..6 {
            let value=h.read_automation(id,param).unwrap();
            h.automate(id,param,value).unwrap();
        }
        assert!(h.automate(id,6,0.).is_err());
    }
    #[test]
    fn stock_rack_processes_and_restores_the_same_devices_without_a_dll_worker(){
        let mut h=super::super::Host::default();
        for (key,_) in CATALOG {
            let r=h.command(&json!({"op":"add","track":"audio","stock":key,"track_kind":"audio","sample_rate":48000})).unwrap();
            let id=r["insert"].clone();
            if key=="BalancePan"{
                for k in ["mono","invert_left"]{h.command(&json!({"op":"stock_parameter","id":id,"parameter":k,"value":true})).unwrap();}
                let mut a=[[0.75,0.25];512];
                h.process("audio",&mut a,48000,&[0.;128],true,0).unwrap();
                assert_eq!(a[511],[-0.25,-0.25]);
            }
            let v=h.command(&json!({"op":"save","id":id})).unwrap();
            let restored=h.command(&json!({"op":"restore","id":id,"state":v["state"]})).unwrap();
            assert_eq!(restored["inserts"][0]["plugin_id"],key);
            h.command(&json!({"op":"remove","id":id})).unwrap();
            assert!(!h.any());
        }
    }
}

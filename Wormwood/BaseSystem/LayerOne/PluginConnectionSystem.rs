//! Desktop plugin control stays on main. Serialized preparation owns DSP and
//! cached automation only; JACK/iOS callbacks never enter this boundary.
use serde_json::{Value, json};
#[path="OfflineInserts.rs"]
mod offline_inserts;
use crate::{native_services::windows_vst2, platform_profile::CURRENT};
#[cfg(any(target_os="ios",test))]
use std::collections::BTreeMap;
#[cfg(any(target_os="wasi",test))]
#[path="../../Platform/Browser/Plugin.rs"]
pub(crate) mod browser_plugin;
#[cfg(target_os = "macos")]
use std::{
    cell::{Cell, RefCell},
    ffi::{CStr, CString, c_char, c_void},
};
#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn ww_plugins_stage_sidechain(p:*mut c_void,id:u64,pcm:*const f32,frames:i32)->bool;
    fn ww_plugins_process_bent_timeline_mapped(p:*mut c_void,track:*const c_char,left:*mut f32,right:*mut f32,frames:i32,rate:f64,start:i64,bpm:f64,quarters:f64,numerator:i32,denominator:i32,held:*const f32,discontinuity:i32,tuned:*const f64,count:i32,bend:f64,graph_latency:u64,clocks:*const f64,clock_count:i32,wheel:i32)->bool;
    fn ww_plugins_create() -> *mut c_void;
    fn ww_plugins_latency_frames(p:*mut c_void,track:*const c_char,chain:*const c_char)->u64;
    fn ww_plugins_process_bent_timeline_compensated(p:*mut c_void,track:*const c_char,left:*mut f32,right:*mut f32,frames:i32,rate:f64,start:i64,bpm:f64,quarters:f64,numerator:i32,denominator:i32,held:*const f32,discontinuity:i32,tuned:*const f64,count:i32,bend:f64,graph_latency:u64)->bool;
    fn ww_plugins_destroy(p: *mut c_void);
    fn ww_plugins_command(p: *mut c_void, q: *const c_char) -> *const c_char;
    fn ww_plugins_automate(p:*mut c_void,insert:u64,parameter:u32,value:f64)->bool;
    fn ww_plugins_reset_stock_automation(p:*mut c_void,track:*const c_char)->bool;
    fn ww_plugins_menu(q: *const c_char) -> i32;
    fn ww_plugins_text_entry(q:*const c_char)->*const c_char;
    fn ww_plugins_process_timeline(
        p: *mut c_void,
        track: *const c_char,
        left: *mut f32,
        right: *mut f32,
        frames: i32,
        rate: f64,
        start: i64,
        bpm: f64,
        quarters: f64,
        numerator: i32,
        denominator: i32,
        held: *const f32,
        discontinuity:i32,
    ) -> bool;
    fn ww_plugins_process_bent_timeline(p:*mut c_void,track:*const c_char,left:*mut f32,right:*mut f32,frames:i32,rate:f64,start:i64,bpm:f64,quarters:f64,numerator:i32,denominator:i32,held:*const f32,discontinuity:i32,tuned:*const f64,count:i32,bend:f64)->bool;
    fn ww_plugins_process_chain_timeline(
        p:*mut c_void,track:*const c_char,left:*mut f32,right:*mut f32,frames:i32,
        rate:f64,start:i64,bpm:f64,quarters:f64,numerator:i32,denominator:i32,
        held:*const f32,chain:*const c_char,discontinuity:i32,
    )->bool;
}
#[cfg(test)]struct TestEffect{track:String,instrument:bool,tail:[f32;2],resets:usize,calls:usize}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PreservedPluginMode {
    Browser,
    OfflineDesktop,
}

#[cfg(any(target_os="ios",target_os="wasi",test))]
struct PreservedInserts {
    rows: Vec<Value>,
    mode: PreservedPluginMode,
    #[cfg(any(target_os="ios",test))]
    stock_bypass: BTreeMap<u64, bool>,
}
#[cfg(any(target_os="ios",test))]
impl PreservedInserts {
    fn bypassed(&self, row: &Value) -> bool {
        row["id"].as_u64().and_then(|id| self.stock_bypass.get(&id).copied())
            .unwrap_or(row["bypassed"] == true)
    }
}
#[cfg(any(target_os="ios",test))]
fn saved_stock_bypass(row: &Value) -> Option<(u64, bool)> {
    if row["stock"] != true { return None; }
    let id = row["id"].as_u64()?;
    // Native status can show a temporary automation value for the stock EQ.
    let bytes = row["saved_state"].as_array()?.iter()
        .map(|value| u8::try_from(value.as_u64()?).ok()).collect::<Option<Vec<_>>>()?;
    let settings: Value = serde_json::from_slice(&bytes).ok()?;
    Some((id, settings["bypassed"].as_bool()?))
}

#[derive(Default)]
pub(crate) struct Connection {
    missing:std::cell::RefCell<offline_inserts::Missing>,
    // Generators live before the host's native effect graph, so arranging
    // and saving the same metronome works with either desktop backend.
    pub(crate) clicks: std::cell::RefCell<crate::workstation::metronome::Bank>,
    windows: std::cell::RefCell<windows_vst2::Host>,
    #[cfg(target_os="ios")]
    pub(crate) mobile:std::cell::RefCell<crate::mobile_stock_chain::Chain>,
    #[cfg(any(target_os="ios",target_os="wasi",test))]
    preserved:std::cell::RefCell<Option<PreservedInserts>>,
    #[cfg(any(target_os="ios",target_os="wasi",test))]
    remote_errors:std::cell::RefCell<std::collections::BTreeMap<String,String>>,
    #[cfg(test)]test_delays: std::cell::RefCell<std::collections::BTreeMap<String,(usize,std::collections::VecDeque<[f32;2]>,Option<(u64,u64,u32)>)>>,
    #[cfg(test)]test_effect:std::cell::RefCell<Option<TestEffect>>,
    continuity:std::cell::RefCell<std::collections::BTreeMap<String,crate::workstation::render_clock::Continuity>>,
    #[cfg(target_os = "macos")]
    native: Cell<*mut c_void>,
    #[cfg(target_os = "macos")]
    prepared_rate: Cell<u32>,
    // Shared timing code can borrow a host snapshot without copying its
    // catalog on each automation tick. Backends that read latency directly
    // leave this null and keep their own insert graph authoritative.
    cached: std::cell::RefCell<Value>,
    // An optional metadata snapshot, independent of the backend. Hosts
    // that provide a live catalog leave it empty and use their own reader.
    cc_cache: std::cell::RefCell<Option<(Value,Value)>>,
    #[cfg(target_os="macos")]
    capture_clocks:RefCell<std::collections::BTreeMap<String,(u64,u32)>>,
}
impl Connection {
    #[cfg(target_os = "wasi")]
    pub(crate) fn set_browser_render_error(&self, track: &str, error: Option<String>) {
        let mut errors = self.remote_errors.borrow_mut();
        if let Some(error) = error {
            errors.insert(track.into(), error);
        } else {
            errors.remove(track);
        }
    }
    pub(crate) fn remote_rows(&self)->Option<Vec<Value>> {
        #[cfg(any(target_os="ios",target_os="wasi",test))] {
            return self.preserved.borrow().as_ref().map(|inserts| inserts.rows.clone());
        }
        #[cfg(not(any(target_os="ios",target_os="wasi",test)))] {None}
    }
    #[cfg(any(target_os="ios",target_os="wasi",test))]
    pub(crate) fn restore_preserved_rows(&self,rows:Vec<Value>,mode:PreservedPluginMode){
        #[cfg(any(target_os="ios",test))]
        let stock_bypass = if mode == PreservedPluginMode::OfflineDesktop {
            rows.iter().filter_map(saved_stock_bypass).collect()
        } else {
            BTreeMap::new()
        };
        *self.preserved.borrow_mut()=Some(PreservedInserts{
            rows,mode,
            #[cfg(any(target_os="ios",test))]
            stock_bypass,
        });
        self.remote_errors.borrow_mut().clear();
        self.continuity.borrow_mut().clear();
    }
    pub(crate) fn missing_row(&self,id:u64)->Option<Value>{
        self.missing.borrow().get(id)
    }
    pub(crate) fn keep_missing(&self,order:usize,row:Value,reason:String)->Result<(),String>{
        self.missing.borrow_mut().keep(order,row,reason)
    }
    pub(crate) fn has_unavailable_desktop_inserts(&self,track:&str,chain:&str)->bool {
        if self.missing.borrow().has(track,chain,false,true) {return true;}
        #[cfg(target_os="ios")] if self.mobile.borrow().unavailable(track,chain){return true;}
        #[cfg(any(target_os="ios",test))]
        {
            return self.preserved.borrow().as_ref().is_some_and(|inserts| {
                inserts.mode==PreservedPluginMode::OfflineDesktop&&inserts.rows.iter().any(|row| {
                    row["track"]==track&&row["chain"].as_str().unwrap_or("playback")==chain
                        &&(!inserts.bypassed(row)||row["instrument"]==true)
                })
            });
        }
        #[cfg(not(any(target_os="ios",test)))] {let _=(track,chain);false}
    }
    #[cfg(test)]pub(crate) fn test_install_tail(&self,track:&str,instrument:bool){*self.test_effect.borrow_mut()=Some(TestEffect{track:track.into(),instrument,tail:[0.;2],resets:0,calls:0});}
    #[cfg(test)]pub(crate) fn test_tail_counters(&self)->(usize,usize){let e=self.test_effect.borrow();let e=e.as_ref().unwrap();(e.resets,e.calls)}
    // Dispatch order is shared across status, commands, track queries and DSP.
    // A preserved project owns its remote rows, even on a machine with a local
    // insert host. Resolve those rows and any injected processors before native
    // dispatch. Otherwise an empty local catalog can mask saved inserts or the
    // offline playback guard, making a round trip depend on the build target.
    pub(crate) fn status(&self) -> Value {
        self.missing.borrow().status(self.clicks.borrow().status(self.backend_status()))
    }
    fn backend_status(&self) -> Value {
        #[cfg(any(target_os="ios",target_os="wasi",test))]
        if let Some(inserts)=self.preserved.borrow().as_ref(){
            let offline=inserts.mode==PreservedPluginMode::OfflineDesktop;
            // Do not copy saved_state or vendor-private payload into a frame/UI
            // snapshot. Persistence reads remote_rows() directly instead.
            let rows=inserts.rows.iter().map(|source|{
                let mut row=json!({});
                for key in ["id","track","chain","name","instrument","stock","format","bypassed"]{if let Some(value)=source.get(key){row[key]=value.clone();}}
                #[cfg(any(target_os="ios",test))]
                if offline {row["bypassed"]=json!(inserts.bypassed(source));}
                if let Some(id)=source["plugin_id"].as_str().filter(|v|v.len()<=1024){row["plugin_id"]=json!(id);}
                let track=source["track"].as_str().unwrap_or("");
                row["remote"]=json!(true);row["available"]=json!(false);
                row["unavailable_reason"]=if offline {json!("Requires the desktop plug-in host")}else {
                    json!(self.remote_errors.borrow().get(track).cloned().unwrap_or_else(||"Controls remain on the connected desktop host".into()))
                };
                row
            }).collect::<Vec<_>>();
            let mut status=json!({"available":false,"remote":true,"scanned":false,"inserts":rows,"catalog":[]});
            if offline&&!inserts.rows.is_empty() {status["desktop_host_required"]=json!(true);}
            return status;
        }

        if CURRENT.vst2_dll_host() { return self.windows.borrow().status(); }
        #[cfg(target_os="ios")] return self.mobile.borrow().status();
        #[cfg(target_os = "macos")]
        if !self.cached.borrow().is_null() { return self.cached.borrow().clone(); }
        #[cfg(target_os="macos")] {
            let mut catalog=crate::stock_host::catalog();
            for (id,name) in [("LShaping","U Shaping EQ"),("Tuner","Tuner"),("VuMeter","VU Meter"),("Sidechain","Sidechain"),("BalancePan","Balance / Pan")]{
                catalog.push(json!({"stock":id,"name":name,"format":"Stock","instrument":false}));
            }
            return json!({"available":true,"scanned":false,"inserts":[],"catalog":catalog});
        }
        json!({"available":cfg!(target_os="macos"),"scanned":false,"inserts":[],"catalog":if cfg!(target_os="macos"){json!([{"stock":"LShaping","name":"U Shaping EQ","format":"Stock","instrument":false},{"stock":"Tuner","name":"Tuner","format":"Stock","instrument":false},{"stock":"VuMeter","name":"VU Meter","format":"Stock","instrument":false},{"stock":"Sidechain","name":"Sidechain","format":"Stock","instrument":false},{"stock":"BalancePan","name":"Balance / Pan","format":"Stock","instrument":false}])}else{json!([])}})
    }
    /// A separate render host keeps offline DSP and automation away from playback.
    pub(crate) fn clone_track(&self, track:&str, kind:&str, rate:u32, root:&str)->Result<Self,String>{
        self.clone_tracks(&[(track,kind)],rate,root)
    }
    pub(crate) fn clone_tracks(&self, tracks:&[(&str,&str)], rate:u32, root:&str)->Result<Self,String>{
        let copy=Self::default();
        #[cfg(test)]for (id,(delay,_,_)) in self.test_delays.borrow().iter(){if tracks.iter().any(|(track,_)|*track==id){copy.test_install_delay(id,*delay);}}
        let status=self.status();
        let mut wanted:Vec<(String,String)>=tracks.iter().map(|(id,kind)|(id.to_string(),kind.to_string())).collect();
        for (track,_) in tracks{for source in crate::workstation::sidechain_routing::sources(&status,track){
            if !wanted.iter().any(|(id,_)|*id==source){
                let kind=if status["inserts"].as_array().into_iter().flatten().any(|p|p["track"]==source&&p["instrument"]==true){"midi"}else{"audio"};
                wanted.push((source,kind.into()));
            }
        }}
        let rows=status["inserts"].as_array().into_iter().flatten().filter(|p|p["plugin_id"]!="Metronome" && wanted.iter().any(|(id,_)|p["track"]==*id)&&p["chain"].as_str().unwrap_or("playback")=="playback").collect::<Vec<_>>();
        if rows.is_empty(){return Ok(copy);}
        if let Some(row)=rows.iter().find(|r|r["offline_placeholder"]==true){
            return Err(format!("Restore or remove the missing plug-in {} before rendering", row["name"].as_str().unwrap_or("insert")));
        }
        let catalog=if rows.iter().any(|p|p["stock"]!=true){copy.command(&json!({"op":"scan","root":root,"user_root":crate::workstation::audio_library::user_root(std::path::Path::new(root))}))?}else{copy.status()};
        for row in rows{
            let (track,kind)=wanted.iter().find(|(id,_)|row["track"]==*id).map(|(id,kind)|(id.as_str(),kind.as_str())).unwrap();
            if row["format"]=="VST2"{return Err("VST2 freeze is unavailable; its bridge supports playback only".into());}
            let saved=self.command(&json!({"op":"save","id":row["id"]}))?;
            let mut request=json!({"op":"add","track":track,"track_kind":kind,"sample_rate":rate,"restore_id":row["id"]});
            if row["stock"]==true{request["stock"]=json!(row["plugin_id"].as_str().unwrap_or("LShaping"));}else{
                let found=catalog["catalog"].as_array().into_iter().flatten().find(|c|c["plugin_id"]==row["plugin_id"]&&c["format"]==row["format"]).ok_or("Frozen render plugin is unavailable")?;
                request["index"]=found["index"].clone();
            }
            let added=copy.command(&request)?;
            let id=added["inserts"].as_array().and_then(|a|a.iter().find(|p|p["id"]==row["id"])).ok_or("Render insert missing")?["id"].clone();
            copy.command(&json!({"op":"restore","id":id,"state":saved["state"]}))?;
            // Stock state already contains authored bypass; the status row may
            // reflect a temporary automation sample from live playback.
            if row["stock"]!=true{copy.command(&json!({"op":"bypass","id":id,"value":row["bypassed"]}))?;}
        }
        Ok(copy)
    }
    pub(crate) fn stage_sidechain(&self,id:u64,pcm:&[[f32;2]])->Result<(),String>{
        if CURRENT.vst2_dll_host(){return self.windows.borrow_mut().stage_sidechain(id,pcm);}
        #[cfg(target_os="macos")]{
            if self.native.get().is_null(){return Ok(());}
            let detector:Vec<f32>=pcm.iter().map(|s|s[0].abs().max(s[1].abs())).collect();
            if !unsafe{ww_plugins_stage_sidechain(self.native.get(),id,detector.as_ptr(),i32::try_from(detector.len()).map_err(|_|"Sidechain buffer too large")?)}{return Err("Cannot stage sidechain detector".into());}
        }
        #[cfg(not(target_os="macos"))]let _=(id,pcm);
        Ok(())
    }

    pub(crate) fn has_track(&self, track: &str, instrument_only: bool) -> bool {
        if self.missing.borrow().has(track,"playback",instrument_only,false){return true;}
        #[cfg(test)]if !instrument_only&&self.test_delays.borrow().contains_key(track){return true;}

        #[cfg(any(target_os="ios",target_os="wasi",test))]
        if let Some(inserts)=self.preserved.borrow().as_ref(){return inserts.rows.iter().any(|r|r["track"]==track&&r["chain"].as_str().unwrap_or("playback")=="playback"&&(!instrument_only||r["instrument"]==true));}

        #[cfg(test)]if self.test_effect.borrow().as_ref().is_some_and(|e|e.track==track&&(!instrument_only||e.instrument)){return true;}
        if CURRENT.vst2_dll_host() { return self.windows.borrow().has_track(track, instrument_only); }
        #[cfg(target_os="ios")] return self.mobile.borrow().rows.iter().any(|r|r.meta["track"]==track&&r.meta["chain"].as_str().unwrap_or("playback")=="playback"&&(!instrument_only||r.meta["instrument"]==true));
        #[cfg(target_os = "macos")]
        return self.cached.borrow()["inserts"].as_array().is_some_and(|a| {
            a.iter()
                .any(|p| p["track"] == track && p["chain"].as_str().unwrap_or("playback")=="playback" && (!instrument_only || p["instrument"] == true))
        });
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (track, instrument_only);
            false
        }
    }
    /// Cached native metadata only; safe on the serialized preparation worker.
    #[cfg(test)]pub(crate) fn test_install_delay(&self,track:&str,frames:usize){self.test_delays.borrow_mut().insert(track.into(),(frames,std::collections::VecDeque::new(),None));}
    pub(crate) fn latency_frames(&self,track:&str,chain:&str,rate:u32)->Result<usize,String>{
        #[cfg(test)]if let Some((frames,_,_))=self.test_delays.borrow().get(track){return Ok(*frames);}

        if self.has_unavailable_desktop_inserts(track,chain){return Ok(0);}
        if CURRENT.vst2_dll_host() {
            return Some(self.windows.borrow().latency(track, chain))
                .filter(|frames| *frames <= rate as usize * 10).ok_or("Plug-in latency exceeds ten seconds".into());
        }
        #[cfg(target_os="ios")] return Ok(self.mobile.borrow().rows.iter().filter(|r|r.meta["track"]==track&&r.meta["chain"].as_str().unwrap_or("playback")==chain).filter_map(|r|r.device.as_ref()).map(|d|d.latency()).sum());
        #[cfg(target_os="macos")] {
            if !self.native.get().is_null(){
                let track=CString::new(track).map_err(|e|e.to_string())?;
                let chain=CString::new(chain).map_err(|e|e.to_string())?;
                let frames=unsafe{ww_plugins_latency_frames(self.native.get(),track.as_ptr(),chain.as_ptr())};
                return usize::try_from(frames).ok().filter(|n|*n<=rate as usize*10).ok_or("Plug-in latency exceeds ten seconds".into());
            }
        }
        let _=(track,chain,rate);Ok(0)
    }
    pub(crate) fn latency_before_insert(&self,id:u64)->usize{
        if CURRENT.vst2_dll_host(){return self.windows.borrow().latency_before_insert(id);}
        // Avoid copying a system-wide plug-in scan for each 1 ms CC tick.
        if !self.missing.borrow().any() {
            let status=self.cached.borrow();
            if !status.is_null(){return Self::latency_from_rows(&status,id);}
        }
        Self::latency_from_rows(&self.status(),id)
    }
    fn latency_from_rows(status:&Value,id:u64)->usize{
        let Some(rows)=status["inserts"].as_array() else{return 0};
        let Some(target)=rows.iter().find(|r|r["id"].as_u64()==Some(id)) else{return 0};
        rows.iter().take_while(|r|r["id"].as_u64()!=Some(id)).filter(|r|r["track"]==target["track"]&&r["chain"]==target["chain"])
            .map(|r|r["latency_frames"].as_u64().unwrap_or(0) as usize).sum()
    }
    pub(crate) fn has_preamp(&self,track:&str)->bool {
        if self.missing.borrow().has(track,"preamp",false,true){return true;}
        #[cfg(target_os="ios")] return self.mobile.borrow().rows.iter().any(|r|r.meta["track"]==track&&r.meta["chain"]=="preamp");
        #[cfg(target_os="macos")]
        return self.cached.borrow()["inserts"].as_array().is_some_and(|rows|rows.iter().any(|p|p["track"]==track&&p["chain"]=="preamp"));
        #[cfg(not(target_os="macos"))] {let _=track;false}
    }
    pub(crate) fn process_preamp(&self,track:&str,pcm:&mut [[f32;2]],rate:u32,capture_start:u64,timeline_start:u64)->Result<(),String>{
        if self.missing.borrow().has(track,"preamp",false,true){return Err("Restore or remove the missing input effect before recording".into());}
        #[cfg(target_os="ios")] return self.mobile.borrow_mut().process(track,"preamp",rate,pcm,&[0.;128],false);
        #[cfg(target_os="macos")] {
            if self.native.get().is_null()||pcm.is_empty(){return Ok(());}
            let next_capture=capture_start.checked_add(pcm.len() as u64).filter(|n|*n<=i64::MAX as u64).ok_or("preamp capture clock overflow")?;
            let continuous=self.capture_clocks.borrow().get(track)==Some(&(capture_start,rate));
            let track_key=track.to_string();let track=CString::new(track).map_err(|e|e.to_string())?;let mut left=[0.;2048];let mut right=[0.;2048];
            for (block,chunk) in pcm.chunks_mut(2048).enumerate(){for (i,p) in chunk.iter().enumerate(){left[i]=p[0];right[i]=p[1];}
                let offset=block*2048;let held=[0.;128];
                let ok=unsafe{ww_plugins_process_chain_timeline(self.native.get(),track.as_ptr(),left.as_mut_ptr(),right.as_mut_ptr(),chunk.len() as i32,rate as f64,(timeline_start+offset as u64) as i64,120.,(timeline_start+offset as u64) as f64/rate as f64*2.,4,4,held.as_ptr(),c"preamp".as_ptr(),i32::from(block==0&&!continuous))};
                if !ok{return Err("native capture preamp processing failed".into());}
                for (i,p) in chunk.iter_mut().enumerate(){*p=[left[i],right[i]];}
            }
            self.capture_clocks.borrow_mut().insert(track_key,(next_capture,rate));
        }
        #[cfg(not(target_os="macos"))] let _=(track,pcm,rate,capture_start,timeline_start);
        Ok(())
    }
    pub(crate) fn any(&self) -> bool {
        if self.missing.borrow().any(){return true;}
        #[cfg(any(target_os="ios",target_os="wasi",test))]
        if let Some(inserts)=self.preserved.borrow().as_ref(){return !inserts.rows.is_empty();}

        #[cfg(target_os="ios")] return !self.mobile.borrow().rows.is_empty();
        #[cfg(test)]if self.test_effect.borrow().is_some(){return true;}
        if CURRENT.vst2_dll_host() { return self.windows.borrow().any(); }
        #[cfg(target_os = "macos")]
        return self.cached.borrow()["inserts"]
            .as_array()
            .is_some_and(|a| !a.is_empty());
        #[cfg(not(target_os = "macos"))]
        false
    }
    pub(crate) fn command(&self, q: &Value) -> Result<Value, String> {
        let adjusted;
        let mut request=q;
        let mut new_instrument=false;
        if self.missing.borrow().any() {
            if q["id"].is_u64() {
                let handled=self.missing.borrow_mut().command(q)?;
                if let Some(result)=handled {return if result.is_null(){Ok(self.status())}else{Ok(result)};}
            }
            if q["op"]=="add" {
                let status=self.status();
                let rows=status["inserts"].as_array().ok_or("No insert host")?;
                let descriptor=status["catalog"].as_array().into_iter().flatten().find(|p|
                    (q["index"].is_u64()&&p["index"]==q["index"])||(q["stock"].is_string()&&p["stock"]==q["stock"]));
                if self.missing.borrow().has(q["track"].as_str().unwrap_or(""),"playback",true,false)
                    && descriptor.is_none_or(|d|d["instrument"]!=false) {
                    return Err("Remove the missing instrument before replacing it".into());
                }
                new_instrument=!rows.iter().any(|p|p["track"]==q["track"] && p["instrument"]==true);
                if let Some(id)=q["restore_id"].as_u64() {
                    if self.missing.borrow().contains(id){return Err("Duplicate plug-in id".into());}
                } else if q["stock"]!="Metronome" {
                    // A native host cannot reserve IDs belonging to unloaded modules.
                    let id=rows.iter().filter_map(|p|p["id"].as_u64()).filter(|&n|n<4_000_000_000).max().unwrap_or(0)+1;
                    let mut add=q.clone();add["restore_id"]=json!(id);
                    adjusted=add;request=&adjusted;
                }
            }
        }
        if self.clicks.borrow().owns(request) {
            let backend=self.missing.borrow().status(self.backend_status());
            return self.clicks.borrow_mut().command(request,backend);
        }
        let mut reorder;
        if request["op"]=="transfer" && self.backend_status()["inserts"].as_array().into_iter().flatten()
            .any(|p|p["id"]==request["id"] && p["chain"]==request["chain"]) {
            // Dragging within a playback chain does not require an audio
            // input or a preamp. This also permits MIDI/Windows reordering.
            reorder=request.clone();
            reorder["op"]=json!("reorder");
            request=&reorder;
        }
        let edit=if self.missing.borrow().any() &&
            matches!(request["op"].as_str(),Some("remove"|"transfer"|"move"|"reorder")) {
            Some(offline_inserts::Edit::plan(self.status(),request)?)
        } else {None};
        let request=edit.as_ref().map_or(request,|e|&e.request);
        let result=self.backend_command(request)?;
        if new_instrument && let Some(instrument)=result["inserts"].as_array().into_iter().flatten()
            .find(|p|p["track"]==request["track"] && p["instrument"]==true) {
            self.missing.borrow_mut().instrument_added(instrument);
        }
        if let Some(edit)=edit {edit.commit(&mut self.missing.borrow_mut());}
        if result["inserts"].is_array(){
            // The uninitialized backend may already have returned full status.
            if result["missing_insert_count"].is_number(){return Ok(result);}
            Ok(self.missing.borrow().status(self.clicks.borrow().status(result)))
        }else{Ok(result)}
    }
    fn backend_command(&self, q: &Value) -> Result<Value, String> {
        #[cfg(any(target_os="ios",target_os="wasi",test))]
        if let Some(inserts)=self.preserved.borrow().as_ref(){
            return match q["op"].as_str(){
                Some("status"|"tick"|"hide"|"prepare_rate")=>Ok(self.status()),
                Some("save")=>inserts.rows.iter().find(|r|r["id"]==q["id"]).map(|r|json!({"state":r["saved_state"]})).ok_or("Unknown remote plug-in".into()),
                _=>Err("Remote plug-in controls are unavailable; edit them on the desktop host".into()),
            };
        }

        if CURRENT.vst2_dll_host() { return self.windows.borrow_mut().command(q); }
        #[cfg(target_os="ios")] return self.mobile.borrow_mut().command(q);
        #[cfg(target_os = "macos")]
        {
            let prepared_rate=if q["op"]=="prepare_rate" {
                Some(q["sample_rate"].as_u64().filter(|r|(8000..=384000).contains(r)).ok_or("invalid plugin sample rate")? as u32)
            }else{None};
            if self.native.get().is_null(){if let Some(rate)=prepared_rate{self.prepared_rate.set(rate);return Ok(self.status());}}
            if self.native.get().is_null() {
                if q["op"] == "tick" || q["op"] == "status" || q["op"] == "hide" {
                    return Ok(self.status());
                }
                let p = unsafe { ww_plugins_create() };
                if p.is_null() {
                    return Err("Cannot create native plugin host".into());
                }
                self.native.set(p);
            }
            let mut request_value=q.clone();
            // Only the activated package catalog grants stock insert construction.
            request_value.as_object_mut().ok_or("Invalid plugin command")?.remove("mirror_device");
            if q["op"]=="add" && let Some(device)=crate::stock_host::catalog().into_iter().find(|c|c["stock"]==q["stock"]){
                request_value["mirror_device"]=device;
            }
            if q["op"]=="scan" {
                let root=q["root"].as_str().ok_or("plugin scan root")?;
                request_value["scan_system_vst"]=json!(crate::workstation::plugin_discovery::scan_enabled());
                request_value["mod_plugins"]=crate::modding::workstation_plugins(std::path::Path::new(root))?;
            }
            if q["op"]=="add" && q["sample_rate"].is_null() && self.prepared_rate.get()!=0 {
                request_value["sample_rate"]=json!(self.prepared_rate.get());
            }
            let request = CString::new(request_value.to_string()).map_err(|e| e.to_string())?;
            let response = unsafe { ww_plugins_command(self.native.get(), request.as_ptr()) };
            if response.is_null() {
                return Err("Empty native plugin response".into());
            }
            let mut result: Value =
                serde_json::from_slice(unsafe { CStr::from_ptr(response) }.to_bytes())
                    .map_err(|e| e.to_string())?;
            if let Some(error) = result["error"].as_str() {
                return Err(error.into());
            }
            if let Some(rate)=prepared_rate{self.prepared_rate.set(rate);}
            if result["inserts"].is_array() {
                if let Some(catalog)=result["catalog"].as_array_mut(){catalog.extend(crate::stock_host::catalog());}
                *self.cached.borrow_mut() = result.clone();
                // Commands are main-thread only. Prewarm controller metadata
                // here so render-side CC evaluation can never query a controller.
                let graph = Self::automation_graph(&result);
                let cached = self.cc_cache.borrow().as_ref().is_some_and(|(previous, _)| *previous == graph);
                if !cached { self.automation_catalog(false)?; }
            }
            Ok(result)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = q;
            Err("Third-party plugin hosting is excluded on this platform".into())
        }
    }
    fn automation_graph(status:&Value)->Value {
        Value::Array(status["inserts"].as_array().map_or_else(Vec::new,|rows|rows.iter()
            .filter(|row|row["chain"].as_str().unwrap_or("playback")=="playback")
            .map(|row|json!({"id":row["id"],"track":row["track"],"name":row["name"],"instrument":row["instrument"],"format":row["format"]})).collect()))
    }
    /// Metadata cache is invalidated by the real insert graph, and refreshed
    /// explicitly when opening/reselecting an automation target.
    // CC destinations are selected by slot. Reinsert offline slots before
    // resolving controls, or automation would jump to the next real device.
    fn complete_catalog(&self, mut catalog:Value)->Value {
        if !self.missing.borrow().any(){return catalog;}
        let status=self.status();
        if let Some(devices)=catalog["devices"].as_array_mut(){
            let mut counts=std::collections::BTreeMap::new();
            for row in status["inserts"].as_array().into_iter().flatten(){
                if row["plugin_id"]=="Metronome" || row["chain"]=="preamp"{continue;}
                let track=row["track"].as_str().unwrap_or("");
                let order=counts.entry(track).or_insert(0);
                if row["offline_placeholder"]==true {
                    let at=devices.iter().enumerate().filter(|(_,d)|d["track"]==track).nth(*order)
                        .map_or(devices.len(),|(i,_)|i);
                    devices.insert(at,json!({"track":track,"id":row["id"],"chain":"playback","label":"OFFLINE",
                        "instrument":row["instrument"],"parameters":[{"label":"Unavailable","writable":false}]}));
                }
                *order+=1;
            }
        }
        catalog
    }
    pub(crate) fn automation_catalog(&self,refresh:bool)->Result<Value,String>{
        self.backend_automation_catalog(refresh).map(|c|self.complete_catalog(c))
    }
    fn backend_automation_catalog(&self,refresh:bool)->Result<Value,String>{
        if CURRENT.vst2_dll_host() {return Ok(self.windows.borrow().automation_catalog());}
        let graph=Self::automation_graph(&self.backend_status());
        if graph.as_array().is_none_or(Vec::is_empty){
            self.cc_cache.borrow_mut().take();
            return Ok(json!({"devices":[]}));
        }
        #[cfg(target_os="macos")] {
            if !refresh {if let Some((old,catalog))=&*self.cc_cache.borrow(){if old==&graph{return Ok(catalog.clone());}}}
            let catalog=self.command(&json!({"op":"automation_catalog"}))?;
            *self.cc_cache.borrow_mut()=Some((graph,catalog.clone()));Ok(catalog)
        }
        #[cfg(target_os="ios")] return self.mobile.borrow_mut().command(&json!({"op":"automation_catalog"}));
        #[cfg(not(target_os="macos"))] {let _=refresh;Ok(json!({"devices":[]}))}
    }
    pub(crate) fn automation_catalog_cached(&self)->Result<Value,String>{
        self.backend_catalog_cached().map(|c|self.complete_catalog(c))
    }
    // Preparation reads only. Keep the borrow scoped and never enter the
    // editor through this callback. The populated desktop cache can contain
    // thousands of controls. Missing devices require the complete, slot-
    // preserving catalog before any CC destination can be resolved.
    pub(crate) fn with_automation_catalog<T>(
        &self, read:impl FnOnce(&Value)->Result<T,String>,
    )->Result<T,String>{
        if !self.missing.borrow().any() {
            if let Some((_,catalog))=&*self.cc_cache.borrow() {
                return read(catalog);
            }
        }
        read(&self.automation_catalog_cached()?)
    }
    fn backend_catalog_cached(&self)->Result<Value,String>{
        if CURRENT.vst2_dll_host() {return Ok(self.windows.borrow().automation_catalog());}
        #[cfg(target_os="ios")] return self.automation_catalog(false);
        #[cfg(target_os="macos")] {
            if let Some((_,catalog))=&*self.cc_cache.borrow(){return Ok(catalog.clone());}
            if self.cached.borrow()["inserts"].as_array().is_some_and(|rows|rows.iter().any(|r|r["chain"].as_str().unwrap_or("playback")=="playback")) {
                return Err("Plugin automation metadata was not prepared on the main thread".into());
            }
        }
        Ok(json!({"devices":[]}))
    }
    // UI owner only. This is deliberately separate from playback's automate().
    pub(crate) fn read_automation(&self,insert:u64,parameter:u32)->Option<f64>{
        if CURRENT.vst2_dll_host() {return self.windows.borrow_mut().read_automation(insert,parameter);}
        self.command(&json!({"op":"read_automation","id":insert,"parameter":parameter})).ok()?
            ["value"].as_f64().filter(|v|v.is_finite() && (0.0..=1.0).contains(v))
    }
    /// Preparation-thread route; native controllers and editor windows remain
    /// on main. Called while the document owner excludes graph/lifecycle edits.
    pub(crate) fn automate(&self,insert:u64,parameter:u32,value:f64)->Result<(),String>{
        if CURRENT.vst2_dll_host() {return self.windows.borrow_mut().automate(insert,parameter,value);}
        #[cfg(target_os="macos")] {
            if self.native.get().is_null(){return Err("Plugin automation has no native host".into());}
            if !unsafe{ww_plugins_automate(self.native.get(),insert,parameter,value)} {
                return Err("Native plugin rejected automation parameter".into());
            }
            Ok(())
        }
        #[cfg(target_os="ios")] return self.mobile.borrow_mut().rows.iter_mut().find(|r|r.meta["id"]==insert).and_then(|r|r.device.as_mut()).ok_or("Unavailable stock insert")?.set(parameter,value,false);
        #[cfg(not(target_os="macos"))] {let _=(insert,parameter,value);Err("Native plugin automation is unavailable".into())}
    }
    pub(crate) fn reset_stock_automation(&self,track:&str)->Result<(),String>{
        if CURRENT.vst2_dll_host() {
            self.windows.borrow_mut().reset_stock_automation(track);
            return Ok(());
        }
        #[cfg(target_os="ios")] for r in self.mobile.borrow_mut().rows.iter_mut().filter(|r|r.meta["track"]==track){if let Some(d)=&mut r.device{d.reset_automation()?;}}
        #[cfg(target_os="macos")] {
            if self.native.get().is_null(){return Ok(());}
            let track=CString::new(track).map_err(|e|e.to_string())?;
            if !unsafe{ww_plugins_reset_stock_automation(self.native.get(),track.as_ptr())}{return Err("Stock EQ automation reset failed".into());}
        }
        #[cfg(not(target_os="macos"))]let _=track;
        Ok(())
    }
    pub(crate) fn process(&self,track:&str,pcm:&mut[[f32;2]],rate:u32,start:u64,clock:[f64;4],held:&[f32;128])->Result<(),String>{
        self.process_clocked(track,pcm,rate,start,clock,held,None)
    }
    pub(crate) fn process_clocked(
        &self,
        track: &str,
        pcm: &mut [[f32; 2]],
        rate: u32,
        start: u64,
        clock: [f64; 4],
        held: &[f32; 128],
        sequence:Option<crate::workstation::render_clock::Sequence>,
    ) -> Result<(), String> {
        self.process_tuned_clocked(track,pcm,rate,start,clock,held,sequence,&[])
    }
    pub(crate) fn process_tuned_clocked(&self,track:&str,pcm:&mut[[f32;2]],rate:u32,start:u64,clock:[f64;4],held:&[f32;128],sequence:Option<crate::workstation::render_clock::Sequence>,tuned:&[[f64;5]])->Result<(),String>{
        self.process_bent_clocked(track,pcm,rate,start,clock,held,sequence,tuned,0.)
    }
    pub(crate) fn process_bent_clocked(&self,track:&str,pcm:&mut[[f32;2]],rate:u32,start:u64,clock:[f64;4],held:&[f32;128],sequence:Option<crate::workstation::render_clock::Sequence>,tuned:&[[f64;5]],bend:f64)->Result<(),String>{
        self.process_bent_compensated(track,pcm,rate,start,clock,held,sequence,tuned,bend,0)
    }
    pub(crate) fn process_bent_compensated(&self,track:&str,pcm:&mut[[f32;2]],rate:u32,start:u64,clock:[f64;4],held:&[f32;128],sequence:Option<crate::workstation::render_clock::Sequence>,tuned:&[[f64;5]],bend:f64,graph_latency:usize)->Result<(),String>{
        self.process_bent_inner(track,pcm,rate,start,clock,held,sequence,tuned,bend,0,graph_latency,None)
    }
    pub(crate) fn process_bent_mapped(&self,track:&str,pcm:&mut[[f32;2]],rate:u32,start:u64,clock:[f64;4],held:&[f32;128],sequence:Option<crate::workstation::render_clock::Sequence>,tuned:&[[f64;5]],bend:f64,wheel:u8,graph_latency:usize,timing:&dyn Fn(usize,usize)->[f64;5])->Result<(),String>{
        self.process_bent_inner(track,pcm,rate,start,clock,held,sequence,tuned,bend,wheel,graph_latency,Some(timing))
    }
    fn process_bent_inner(&self,track:&str,pcm:&mut[[f32;2]],rate:u32,start:u64,clock:[f64;4],held:&[f32;128],sequence:Option<crate::workstation::render_clock::Sequence>,tuned:&[[f64;5]],bend:f64,wheel:u8,graph_latency:usize,timing:Option<&dyn Fn(usize,usize)->[f64;5]>)->Result<(),String>{
        #[cfg(test)]if let Some((delay,history,next))=self.test_delays.borrow_mut().get_mut(track){
            let current=sequence.map_or((0,start,rate),|s|(s.generation,s.frame,rate));
            if *next!=Some(current){history.clear();history.resize(*delay,[0.;2]);}
            for sample in pcm.iter_mut(){history.push_back(*sample);*sample=history.pop_front().unwrap();}
            *next=Some((current.0,current.1+pcm.len()as u64,rate));return Ok(());
        }
        if self.has_unavailable_desktop_inserts(track,"playback") {
            pcm.fill([0.;2]);
            return Ok(());
        }
        #[cfg(target_os="wasi")]
        if self.preserved.borrow().is_some(){
            let error=if !tuned.is_empty()||bend!=0.{Some("Remote tuning and pitch bend are not supported yet".to_string())}else{
                let mut result=Ok(());
                for (block,chunk) in pcm.chunks_mut(2048).enumerate(){
                    let offset=block*2048;
                    let mut sub_clock=clock;sub_clock[1]+=offset as f64/rate as f64*clock[0]/60.;
                    if let Err(error)=browser_plugin::process(track,chunk,rate,start+offset as u64,sub_clock,held,sequence.map(|s|crate::workstation::render_clock::Sequence{generation:s.generation,frame:s.frame+offset as u64})){result=Err(error);break;}
                }
                result.err()
            };
            if let Some(error)=error{pcm.fill([0.;2]);self.remote_errors.borrow_mut().insert(track.into(),error);}else{self.remote_errors.borrow_mut().remove(track);}
            return Ok(());
        }
        #[cfg(test)]if let Some(effect)=self.test_effect.borrow_mut().as_mut().filter(|e|e.track==track){
            let reset=sequence.is_none_or(|s|self.continuity.borrow().get(track).copied().unwrap_or_default().discontinuity(s,rate));
            if reset{effect.tail=[0.;2];effect.resets+=1;}
            effect.calls+=1;
            for sample in pcm.iter_mut(){for ch in 0..2{let input=if effect.instrument{held.iter().sum()}else{sample[ch]};effect.tail[ch]=input+effect.tail[ch]*0.5;sample[ch]=effect.tail[ch];}}
            if let Some(s)=sequence{self.continuity.borrow_mut().entry(track.into()).or_default().commit(s,pcm.len(),rate);}else{self.continuity.borrow_mut().remove(track);}
            return Ok(());
        }
        if CURRENT.vst2_dll_host() {
            if !tuned.is_empty() || bend != 0. {
                return Err("Tuning and pitch bend are unavailable in the Windows VST2 host".into());
            }
            let reset = sequence.is_none_or(|s| self.continuity.borrow().get(track)
                .copied().unwrap_or_default().discontinuity(s,rate));
            self.windows.borrow_mut().process(track, pcm, rate, held, reset, wheel)?;
            if let Some(s) = sequence {
                self.continuity.borrow_mut().entry(track.into()).or_default().commit(s,pcm.len(),rate);
            } else {
                self.continuity.borrow_mut().remove(track);
            }
            return Ok(());
        }
        #[cfg(target_os="ios")] {
            let reset=sequence.is_some_and(|s|self.continuity.borrow().get(track).copied().unwrap_or_default().discontinuity(s,rate));
            self.mobile.borrow_mut().process(track,"playback",rate,pcm,held,reset)?;
            if let Some(s)=sequence{self.continuity.borrow_mut().entry(track.into()).or_default().commit(s,pcm.len(),rate);}
            else {self.continuity.borrow_mut().remove(track);}
            return Ok(());
        }
        if sequence.is_none(){self.continuity.borrow_mut().remove(track);}
        #[cfg(target_os = "macos")]
        {
            if self.native.get().is_null() || pcm.is_empty() {
                return Ok(());
            }
            let track_id=track;
            let track = CString::new(track).map_err(|e| e.to_string())?;
            let mut left = [0.; 2048];
            let mut right = [0.; 2048];
            for (block, chunk) in pcm.chunks_mut(2048).enumerate() {
                for (i, p) in chunk.iter().enumerate() {
                    left[i] = p[0];
                    right[i] = p[1];
                }
                let offset = block * 2048;
                let s=sequence.map(|s|crate::workstation::render_clock::Sequence{generation:s.generation,frame:s.frame+offset as u64});
                let reset=s.map_or(-1,|s|i32::from(self.continuity.borrow().get(track_id).copied().unwrap_or_default().discontinuity(s,rate)));
                let mut transport=Vec::<f64>::new();
                if let Some(timing)=timing {
                    let status=self.cached.borrow();let mut latency=graph_latency;
                    if let Some(rows)=status["inserts"].as_array(){for row in rows.iter().filter(|r|r["track"]==track_id&&r["chain"].as_str().unwrap_or("playback")=="playback"){
                        transport.push(latency as f64);transport.extend_from_slice(&timing(offset,latency));
                        latency=latency.checked_add(row["latency_frames"].as_u64().unwrap_or(0)as usize).ok_or("Plug-in latency overflow")?;
                    }}
                    if transport.len()/6>128{return Err("Too many timing stages in plug-in chain".into());}
                }
                let ok = unsafe {
                    ww_plugins_process_bent_timeline_mapped(
                        self.native.get(),
                        track.as_ptr(),
                        left.as_mut_ptr(),
                        right.as_mut_ptr(),
                        chunk.len() as i32,
                        rate as f64,
                        (start + offset as u64) as i64,
                        clock[0],
                        clock[1] + offset as f64 / rate as f64 * clock[0] / 60.,
                        clock[2] as i32,
                        clock[3] as i32,
                        held.as_ptr(),
                        reset,
                        tuned.as_ptr().cast(),tuned.len()as i32,bend,graph_latency as u64,transport.as_ptr(),(transport.len()/6)as i32,i32::from(wheel),
                    )
                };
                if !ok {
                    self.continuity.borrow_mut().remove(track_id);
                    return Err("Native plugin processing failed (bends require pitch-wheel support; microtones require native tuning or declared MPE support)".into());
                }
                if let Some(s)=s{self.continuity.borrow_mut().entry(track_id.into()).or_default().commit(s,chunk.len(),rate);}
                for (i, p) in chunk.iter_mut().enumerate() {
                    *p = [left[i], right[i]];
                }
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (track, pcm, rate, start, clock, held,sequence);
        Ok(())
    }
}
#[cfg(target_os = "macos")]
impl Drop for Connection {
    fn drop(&mut self) {
        if !self.native.get().is_null() {
            unsafe {
                ww_plugins_destroy(self.native.get());
            }
        }
    }
}

pub(crate) fn dispatch(
    host: &mut crate::host::Host,
    hook: &str,
    input: &Value,
) -> Result<Value, String> {
    match hook {
        "Status" => host.workstation.with(|s|Ok(s.plugins.status())),
        "Command" => {
            let mut q = input.clone();
            if q["op"] == "scan" {
                q["root"] = json!(host.root().to_string_lossy());
                q["user_root"] = json!(crate::workstation::audio_library::user_root(host.root()));
            }
            if q["op"] == "transfer" {
                let status=host.workstation.with(|s|Ok(s.plugins.status()))?;
                q["track"]=status["inserts"].as_array().and_then(|a|a.iter().find(|p|p["id"]==q["id"])).ok_or("Unknown insert")?["track"].clone();
            }
            if q["op"] == "add" || q["op"] == "transfer" {
                let snapshot = host.invoke("WorkstationDataSystem.Snapshot", Value::Null)?;
                let track = snapshot["tracks"].as_array().into_iter().flatten().chain(snapshot["buses"].as_array().into_iter().flatten().filter(|b|(b["kind"]=="mix"||b["kind"]=="channel")))
                    .find(|t|t["id"]==q["track"])
                    .ok_or("Select a track before adding a plugin")?;
                q["track_kind"] = track["kind"].clone();
            }
            host.workstation.with(|document| {
            if document.freeze.busy() && !matches!(q["op"].as_str(),Some("status"|"tick"|"hide"|"automation_catalog"|"browser_preview"|"browser_preview_cancel")){return Err("Finish or cancel track freeze first".into());}
            let status=document.plugins.status();
            let target=q["track"].as_str().or_else(||status["inserts"].as_array().into_iter().flatten().find(|p|p["id"]==q["id"]).and_then(|p|p["track"].as_str()));
            if target.is_some_and(|id|document.freeze.frozen(id)) && !matches!(q["op"].as_str(),Some("status"|"tick"|"hide"|"automation_catalog"|"browser_preview"|"browser_preview_cancel")){return Err("Frozen track inserts are locked until flattening".into());}
            if let Some(row)=status["inserts"].as_array().into_iter().flatten().find(|row|row["id"]==q["id"]&&row["plugin_id"]=="Sidechain"){
                let replacement=if q["op"]=="stock_parameter"&&q["parameter"]=="source"{Some(q["value"].clone())}
                    else if q["op"]=="restore"{let bytes:Vec<u8>=serde_json::from_value(q["state"].clone()).map_err(|e|e.to_string())?;let state:Value=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;state.get("source").cloned()}else{None};
                if let Some(source)=replacement{
                    let id=source.as_str().ok_or("Invalid sidechain source")?;
                    crate::workstation::sidechain_routing::validate_source(document,id)?;
                    if source==row["track"]{return Err("Sidechain source must be another track".into());}
                    let mut proposed=status.clone();
                    for row in proposed["inserts"].as_array_mut().unwrap(){if row["id"]==q["id"]{row["state"]["source"]=source.clone();}}
                    crate::workstation::sidechain_routing::validate(document,&proposed,None)?;
                }
            }
            let movement=matches!(q["op"].as_str(),Some("stock_parameter"|"parameter"|"bypass"));
            if document.automation_writing() {
                if matches!(q["op"].as_str(),Some("add"|"remove"|"move"|"reorder"|"transfer")){
                    return Err("Stop automation recording before changing the insert chain".into());
                }
                if movement {document.sample_automation(q["id"].as_u64());}
            }
            let result = document.plugin_edit(&q,&status)?;
            if document.automation_writing() {
                if movement {document.sample_automation(q["id"].as_u64());}
                else if q["op"]=="tick" {document.sample_automation(None);}
            }
            Ok(result)
            })
        }
        "Menu" => {
            #[cfg(target_os = "macos")]
            {
                if input["text_entry"].is_object() {
                    let request=CString::new(input["text_entry"].to_string()).map_err(|e|e.to_string())?;
                    let reply=unsafe{ww_plugins_text_entry(request.as_ptr())};
                    if reply.is_null(){return Err("Native lane name entry returned no result".into());}
                    return serde_json::from_slice(unsafe{CStr::from_ptr(reply)}.to_bytes()).map_err(|e|e.to_string());
                }
                let rows = CString::new(input["items"].to_string()).map_err(|e| e.to_string())?;
                Ok(json!({"selection":unsafe{ww_plugins_menu(rows.as_ptr())}}))
            }
            #[cfg(not(target_os = "macos"))]
            {
                let _ = input;
                Err("Plugin menu is desktop only".into())
            }
        }
        _ => Err("Unknown plugin connection hook".into()),
    }
}

#[cfg(all(test,target_os="macos"))]
mod preparation_tests {
    use super::*;
    #[test]
    fn prepare_rate_is_lazy_and_rejects_invalid_rates_without_mutation(){
        let c=Connection::default();
        c.command(&json!({"op":"prepare_rate","sample_rate":44100})).unwrap();
        assert!(c.native.get().is_null());assert_eq!(c.prepared_rate.get(),44100);
        assert!(c.command(&json!({"op":"prepare_rate","sample_rate":0})).is_err());
        assert_eq!(c.prepared_rate.get(),44100);
        assert!(c.native.get().is_null());
    }
    #[test]
    fn worker_metadata_never_creates_a_native_host_and_empty_graph_retires_cache(){
        let c=Connection::default();
        assert_eq!(c.automation_catalog_cached().unwrap(),json!({"devices":[]}));
        *c.cached.borrow_mut()=json!({"inserts":[{"id":1,"track":"a","stock":false}]});
        assert!(c.automation_catalog_cached().is_err());assert!(c.native.get().is_null());
        *c.cc_cache.borrow_mut()=Some((json!([]),json!({"devices":[{"id":1}]})));
        *c.cached.borrow_mut()=json!({"inserts":[]});
        assert_eq!(c.automation_catalog(false).unwrap(),json!({"devices":[]}));
        assert_eq!(c.automation_catalog_cached().unwrap(),json!({"devices":[]}));
    }
}

#[cfg(all(test,target_os="macos"))] mod stock_automation_tests {
 use super::*;
 #[test]fn native_eq_catalog_and_normalized_parameters_reach_processor(){
  let c=Connection::default();
  let status=c.command(&json!({"op":"add","track":"a","track_kind":"audio","stock":"LShaping"})).unwrap();
  let id=status["inserts"][0]["id"].as_u64().unwrap();
  let catalog=c.automation_catalog(true).unwrap();assert_eq!(catalog["devices"][0]["parameters"].as_array().unwrap().len(),6);
  for (parameter,value) in [(0,0.75),(1,0.25),(2,0.9),(3,1.),(4,0.),(5,1.)]{c.automate(id,parameter,value).unwrap();}
  let status=c.command(&json!({"op":"status"})).unwrap();let state=&status["inserts"][0]["state"];
  assert_eq!(state["gain_db"],12.);assert_eq!(state["bypassed"],true);
  assert_eq!(state["edges"][0]["slope_db_oct"],48);assert_eq!(state["edges"][1]["slope_db_oct"],6);
  assert!(state["edges"][0]["frequency_hz"].as_f64().unwrap()<state["edges"][1]["frequency_hz"].as_f64().unwrap());
  assert!(c.automate(id,6,0.5).is_err());assert!(c.automate(id,0,1.1).is_err());
 }
}

#[cfg(test)]mod remote_metadata_tests{
 use super::*;
 #[test]fn browser_plugin_metadata_keeps_opaque_state_out_of_status_and_does_not_mutate_it(){
  let connection=Connection::default();let row=json!({"id":4,"track":"lead","name":"Synth","format":"VST3","instrument":true,"chain":"playback","saved_state":{"private":"opaque"},"vendor_extra":{"arbitrary":[1,2,3]}});
  connection.restore_preserved_rows(vec![row.clone()],PreservedPluginMode::Browser);
  let status=connection.status();assert_eq!(status["inserts"][0]["name"],"Synth");assert!(status["inserts"][0].get("saved_state").is_none());assert!(status["inserts"][0].get("vendor_extra").is_none());
  assert!(connection.has_track("lead",true));assert!(connection.any());assert!(!connection.has_track("other",false));
  assert_eq!(connection.remote_rows().unwrap(),vec![row]);assert!(connection.command(&json!({"op":"remove","id":4})).is_err());assert_eq!(connection.command(&json!({"op":"save","id":4})).unwrap()["state"]["private"],"opaque");
 }
}

//! Development-only pure UI reload. Host/project/audio state never enters a module.
//! AGENTS: Do not use or activate hot reloading unless the user explicitly asks.
//! For ordinary development, use ./Build.command and the canonical Mirror.app.
use super::{panel_layout_core::{Options, Rect, Viewport}, panel_motion::Snapshot};

// Normal builds must never start a watcher against the source workspace:
// that touches Documents before the user has agreed to file access. Merely
// retaining reload support in the binary does not authorize activating it.
fn opt_in(value:Option<&str>)->bool {value==Some("1")}
fn enabled()->bool {opt_in(std::env::var("WORMWOOD_UI_RELOAD").ok().as_deref())}
#[cfg(test)]
#[test]
fn reload_requires_explicit_opt_in(){
    assert!(!opt_in(None));assert!(!opt_in(Some("")));assert!(!opt_in(Some("0")));
    assert!(opt_in(Some("1")));
}

pub(crate) fn layout(v:Viewport,s:&Snapshot,o:Options,preamp:bool)->Option<Result<[Rect;4],String>> {
    if !enabled(){return None;}
    #[cfg(all(target_os="macos",not(test)))]
    { native::layout(v,s,o,preamp) }
    #[cfg(any(not(target_os="macos"),test))]
    { let _=(v,s,o,preamp); None }
}
/// Called once before input and presentation, never from an audio callback.
pub(crate) fn poll(v:Viewport,s:&Snapshot,o:Options)->bool {
    if !enabled(){return false;}
    #[cfg(all(target_os="macos",not(test)))]
    { native::poll(v,s,o) }
    #[cfg(any(not(target_os="macos"),test))]
    { let _=(v,s,o); false }
}
pub(crate) fn notice()->Option<String> {
    if !enabled(){return None;}
    #[cfg(all(target_os="macos",not(test)))]
    { native::STATE.with(|s|s.borrow().notice.clone()) }
    #[cfg(any(not(target_os="macos"),test))]
    { None }
}

#[cfg(target_os="macos")]
mod native {
    use super::*;
    use super::super::reload_protocol::{Request,Reply,Entry,VERSION,SYMBOL,CONTRACT};
    use std::{cell::RefCell,path::{Path,PathBuf},sync::mpsc,time::Duration};
    struct Module { _library:libloading::Library, entry:Entry, generation:String }
    impl Module {
        fn evaluate(&self,request:&Request)->Result<[Rect;4],String> {
            let mut reply=Reply::default();
            let status=unsafe{(self.entry)(VERSION,request,&mut reply)};
            if status!=0 {return Err(format!("module rejected request ({status})"));}
            reply.checked(request.operation==1).ok_or_else(||"module returned invalid geometry".into())
        }
    }
    enum Event { Candidate(Module), Builtin, Error(String) }
    struct Retire { module:Option<Module>, status:serde_json::Value }
    #[derive(Default)]
    pub(super) struct State {
        module:Option<Module>, previous:Option<Module>, rejected:Option<String>, receiver:Option<mpsc::Receiver<Event>>,
        retire:Option<mpsc::Sender<Retire>>, pub(super) notice:Option<String>,
    }
    thread_local! {pub(super) static STATE:RefCell<State>=RefCell::new(State::default());}
    fn directory()->PathBuf {Path::new(env!("CARGO_MANIFEST_DIR")).join("output/hot-reload")}
    fn record(path:&Path,value:&serde_json::Value) {
        let tmp=path.join("runtime-status.tmp");
        if let Ok(bytes)=serde_json::to_vec_pretty(value) {
            if std::fs::write(&tmp,bytes).is_ok() {let _=std::fs::rename(tmp,path.join("runtime-status.json"));}
        }
    }
    fn load(path:&Path,manifest:&serde_json::Value)->Result<Module,String> {
        if manifest["schema"]!=1 || manifest["contract"].as_str()!=Some(&format!("{CONTRACT:016x}")) {
            return Err("UI contract changed; rebuild Mirror.app before reloading".into());
        }
        let generation=manifest["generation"].as_str().ok_or("missing UI generation")?;
        if generation.len()!=64 || !generation.bytes().all(|c|c.is_ascii_hexdigit()) {return Err("invalid UI generation".into());}
        let file=format!("ui-{generation}.dylib");
        if manifest["library"].as_str()!=Some(file.as_str()) {return Err("invalid UI library path".into());}
        let canonical=path.join(file).canonicalize().map_err(|e|e.to_string())?;
        if canonical.parent()!=Some(path.canonicalize().map_err(|e|e.to_string())?.as_path()) {return Err("UI library escapes development directory".into());}
        let library=unsafe{libloading::Library::new(canonical)}.map_err(|e|e.to_string())?;
        let entry=unsafe{*library.get::<Entry>(SYMBOL).map_err(|e|e.to_string())?};
        let module=Module{_library:library,entry,generation:generation.into()};
        // Validate off the UI thread before offering a candidate. Changes are
        // allowed; these checks enforce finite geometry, not pixel identity.
        for [width,height] in [[1280.,720.],[720.,1280.],[2400.,1000.]] {
            for scale in [0.25,0.61,1.] {for open in [false,true] {for swap in [false,true] {
                let snapshot=Snapshot{extensions:[if open {1.} else {0.};4],open:[open;4],..Snapshot::default()};
                for preamp in [false,true] {
                    module.evaluate(&Request::new(Viewport{width,height,canvas_scale:scale},&snapshot,
                        Options{swap_sides:swap,swap_horizontal:swap,..Options::default()},preamp))?;
                }
            }}}
        }
        Ok(module)
    }
    fn start(state:&mut State) {
        let (tx,rx)=mpsc::sync_channel(1);
        let (retire_tx,retire_rx)=mpsc::channel::<Retire>();
        state.receiver=Some(rx);state.retire=Some(retire_tx);
        std::thread::Builder::new().name("wormwood-ui-reload".into()).spawn(move|| {
            let path=directory();let mut observed=String::new();
            loop {
                while let Ok(retired)=retire_rx.try_recv() {record(&path,&retired.status);drop(retired.module);}
                let result=std::fs::read(path.join("current.json"));
                let key=match &result {Ok(bytes)=>String::from_utf8_lossy(bytes).into_owned(),Err(e) if e.kind()==std::io::ErrorKind::NotFound=>"disabled".into(),Err(e)=>format!("read error: {e}")};
                if key!=observed {
                    let event=match result {
                        Ok(bytes) if bytes.len()<=4096=>serde_json::from_slice(&bytes).map_err(|e|e.to_string()).and_then(|m|load(&path,&m)).map(Event::Candidate).unwrap_or_else(Event::Error),
                        Ok(_)=>Event::Error("UI manifest exceeds 4096 bytes".into()),
                        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Event::Builtin,
                        Err(e)=>Event::Error(e.to_string()),
                    };
                    match tx.try_send(event) {Ok(())=>observed=key,Err(mpsc::TrySendError::Disconnected(_))=>break,Err(mpsc::TrySendError::Full(_))=>{}}
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        }).expect("start UI reload observer");
    }
    fn retire(state:&State,module:Option<Module>,error:Option<String>) {
        let status=serde_json::json!({"schema":1,"pid":std::process::id(),"active_generation":state.module.as_ref().map(|m|&m.generation),
            "mode":if state.module.is_some(){"reloaded"}else{"builtin"},"error":error});
        if let Some(sender)=&state.retire {let _=sender.send(Retire{module,status});}
    }
    pub(super) fn poll(v:Viewport,s:&Snapshot,o:Options)->bool {
        STATE.with(|cell| {
            let mut state=cell.borrow_mut();if state.receiver.is_none(){start(&mut state);}
            if let Some(error)=state.rejected.take() {
                let failed=state.module.take();state.module=state.previous.take();
                state.notice=Some(format!("UI reload rejected: {error}; previous UI retained"));
                retire(&state,failed,Some(error));return true;
            }
            let event=state.receiver.as_ref().unwrap().try_recv().ok();
            match event {
                Some(Event::Candidate(module))=> {
                    let result=module.evaluate(&Request::new(v,s,o,false)).and_then(|_|module.evaluate(&Request::new(v,s,o,true)));
                    if let Err(error)=result {state.notice=Some(format!("UI reload rejected: {error}"));retire(&state,Some(module),Some(error));return false;}
                    state.notice=Some(format!("UI reload {}",&module.generation[..8]));
                    let retired=state.previous.take();
                    state.previous=state.module.replace(module);retire(&state,retired,None);true
                }
                Some(Event::Builtin)=>{let old=state.module.take();let previous=state.previous.take();let changed=old.is_some();state.notice=None;retire(&state,old,None);retire(&state,previous,None);changed}
                Some(Event::Error(error))=>{state.notice=Some(format!("UI reload rejected: {error}"));retire(&state,None,Some(error));false}
                None=>false,
            }
        })
    }
    pub(super) fn layout(v:Viewport,s:&Snapshot,o:Options,preamp:bool)->Option<Result<[Rect;4],String>> {
        STATE.with(|cell| {
            let mut state=cell.borrow_mut();
            let request=Request::new(v,s,o,preamp);
            if state.rejected.is_some() {
                return state.previous.as_ref().map(|m|m.evaluate(&request).or_else(|_|request.evaluate().and_then(|r|r.checked(preamp).ok_or_else(||"invalid built-in layout".into()))));
            }
            let result=state.module.as_ref()?.evaluate(&request);
            if let Err(error)=&result {
                // Invalid host input is still an ordinary layout error. A module
                // failure on valid input must never tear down the DAW session.
                if let Ok(builtin)=request.evaluate() {
                    let fallback=state.previous.as_ref().and_then(|m|m.evaluate(&request).ok())
                        .or_else(||builtin.checked(preamp));
                    state.rejected=Some(error.clone());
                    return fallback.map(Ok);
                }
            }
            Some(result)
        })
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        fn fixture(name:&str)->(PathBuf,serde_json::Value) {
            let path=PathBuf::from(std::env::var_os("WORMWOOD_UI_TEST_FIXTURES").expect("fixture directory")).join(name);
            let manifest=serde_json::from_slice(&std::fs::read(path.join("current.json")).unwrap()).unwrap();
            (path,manifest)
        }
        #[test]
        #[ignore = "requires generated libraries: python3 BuildSupport/verify_ui_reload.py"]
        fn real_library_swaps_at_frame_boundary_and_rejection_retains_previous() {
            let view=Viewport{width:1280.,height:720.,canvas_scale:1.};
            let snapshot=Snapshot{extensions:[1.;4],open:[true;4],..Snapshot::default()};
            let options=Options::default();
            let (path,manifest)=fixture("baseline");let baseline=load(&path,&manifest).unwrap();
            let (tx,rx)=mpsc::sync_channel(1);
            STATE.with(|s|*s.borrow_mut()=State{receiver:Some(rx),..State::default()});
            tx.send(Event::Candidate(baseline)).unwrap();assert!(poll(view,&snapshot,options));
            let old=layout(view,&snapshot,options,false).unwrap().unwrap();
            let (path,manifest)=fixture("changed");let changed=load(&path,&manifest).unwrap();
            tx.send(Event::Candidate(changed)).unwrap();
            assert_eq!(layout(view,&snapshot,options,false).unwrap().unwrap(),old,"publication alone cannot change a frame");
            assert!(poll(view,&snapshot,options));
            let new=layout(view,&snapshot,options,false).unwrap().unwrap();assert_ne!(old,new);
            let (path,manifest)=fixture("baseline");let mut incompatible=manifest;
            incompatible["contract"]=serde_json::json!("wrong");assert!(load(&path,&incompatible).is_err());
            let (path,manifest)=fixture("invalid");assert!(load(&path,&manifest).is_err());
            tx.send(Event::Error("rejected test candidate".into())).unwrap();assert!(!poll(view,&snapshot,options));
            assert_eq!(layout(view,&snapshot,options,false).unwrap().unwrap(),new);
            tx.send(Event::Builtin).unwrap();assert!(poll(view,&snapshot,options));assert!(layout(view,&snapshot,options,false).is_none());
            STATE.with(|s|*s.borrow_mut()=State::default());
        }
        #[test]
        #[ignore = "requires generated libraries: python3 BuildSupport/verify_ui_reload.py"]
        fn unexpected_runtime_failure_rolls_back_without_losing_session() {
            let view=Viewport{width:1280.,height:720.,canvas_scale:1.};let snapshot=Snapshot::default();let options=Options::default();
            let (tx,rx)=mpsc::sync_channel(1);STATE.with(|s|*s.borrow_mut()=State{receiver:Some(rx),..State::default()});
            let (path,manifest)=fixture("baseline");tx.send(Event::Candidate(load(&path,&manifest).unwrap())).unwrap();assert!(poll(view,&snapshot,options));
            let (path,manifest)=fixture("late_failure");tx.send(Event::Candidate(load(&path,&manifest).unwrap())).unwrap();assert!(poll(view,&snapshot,options));
            let wide=Viewport{width:3000.,..view};
            assert!(layout(wide,&snapshot,options,false).unwrap().is_ok(),"previous version supplies geometry on failure");
            assert!(poll(wide,&snapshot,options));
            assert!(STATE.with(|s|s.borrow().module.as_ref().unwrap().generation.starts_with('a')));
            STATE.with(|s|*s.borrow_mut()=State::default());
        }
    }

}

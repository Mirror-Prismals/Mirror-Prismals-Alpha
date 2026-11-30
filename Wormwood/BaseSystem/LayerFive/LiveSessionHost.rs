//! Foreground hosting belongs to the running DAW. The control loop applies
//! peer edits at an idle frame boundary and archives completed desktop saves.
use crate::{
    host::Host,
    workstation::{host_audio, project, remote_control::Server, session_history::{History,LIMIT}, session_relay::Relay},
};
use serde_json::{Value, json};
use std::{ffi::{CString, c_char}, fs::File, path::PathBuf, thread::{self, JoinHandle}, time::{Duration, Instant}};

const DESKTOP_QUIET: Duration = Duration::from_millis(350);
const WAITING: &str = "Desktop is busy. Changes will sync when it is idle.";
const STALE: &str = "Session changed; refresh history before sending edits. Your local copy is unchanged.";
const STORAGE_ERROR: &str = "Session history could not be saved";

unsafe extern "C" {
    fn ww_live_host_show(url: *const c_char);
    fn ww_live_host_end();
    fn ww_live_host_action() -> u32;
    fn ww_live_host_state(state: u32);
    fn ww_live_host_link(url: *const c_char);
    fn ww_live_host_local(url: *const c_char);
}

struct SavedRevision {
    history: History,
    document_revision: u64,
    envelope: Value,
}

fn envelope(history: &History) -> Result<Value, String> {
    let project: Value = serde_json::from_slice(&history.read(history.revision())?).map_err(|e| e.to_string())?;
    Ok(json!({"session_id":history.id,"revision":history.revision(),"history":history.list()?,"live_editing":true,"project":project}))
}

pub(super) struct LiveHost {
    listener: Server,
    link: CString,
    relay: Option<Relay>,
    project: LiveProject,
}

struct LiveProject {
    path: PathBuf,
    opened_project: u64,
    history: Option<History>,
    archive: Option<JoinHandle<Result<SavedRevision, String>>>,
    published_document: u64,
    observed_document: u64,
    changed_at: Instant,
}

fn document_revision(host: &Host) -> Result<u64, String> {
    host.workstation.with(|state| Ok(state.document_revision()))
}

fn playing(host: &mut Host) -> Result<bool, String> {
    if !host.system_enabled("EnvironmentAudioSystem") {return Ok(false);}
    let status = host.invoke("EnvironmentAudioSystem.Status", Value::Null)?;
    Ok(status["transport"]["playing"] == true || status["transport"]["recording"] == true)
}

impl LiveHost {
    pub(super) fn start(host: &mut Host) -> Result<Self, String> {
        let path = host.audio_workstation.project.current_host_path(host)?;
        let mut runtime = std::mem::take(&mut host.audio_workstation.project);
        let saved = runtime.flush(host);
        host.audio_workstation.project = runtime;
        saved?;
        let mut revision = document_revision(host)?;
        let history = History::open(&path)?;
        let listener = Server::start_foreground().map_err(|error| format!("Could not start hosting: {error}"))?;
        let snapshot = envelope(&history)?;
        if !history.source_at_head() {
            // A previously accepted peer revision may have survived a crash
            // between the history commit and the ordinary Current autosave.
            if playing(host)? {return Err("Pause playback to recover your last hosted version.".into());}
            revision = project::install_shared(&host.workstation, &snapshot["project"], revision, || Ok(history.revision()))?.1;
        }
        host_audio::publish(snapshot)?;
        let link = CString::new(listener.pairing_url.as_str()).map_err(|e|e.to_string())?;
        Ok(Self {
            listener, link, relay:None,
            project:LiveProject {
                path, opened_project:host.audio_workstation.project.opened_project(),
                history:Some(history), archive:None, published_document:revision,
                observed_document:revision, changed_at:Instant::now(),
            },
        })
    }

    pub(super) fn show(&self) { unsafe { ww_live_host_show(self.link.as_ptr()); } }

    /// Called after this frame's edit and input sampling. None of this runs in
    /// the audio callback. A closed panel leaves the session active.
    pub(super) fn pump(&mut self, host: &mut Host, interaction_busy: bool) -> Result<bool, String> {
        if host.audio_workstation.project.opened_project() != self.project.opened_project {return Ok(false);}
        match unsafe { ww_live_host_action() } {
            2 => return Ok(false),
            1 => self.toggle_relay(),
            _ => {}
        }
        self.poll_relay();
        let revision = document_revision(host)?;
        let completed = host.audio_workstation.project.completed_revision();
        self.project.archive_desktop(revision, completed)?;
        let project = &mut self.project;
        let mut failure = None;
        self.listener.pump(|name, value| {
            if name == "EnvironmentAudioSystem.Status" {return Ok(json!({"session_available":true,"transport":null}));}
            if name == "plugin-capabilities" {
                return Ok(json!({"ok":true,"enabled":false,"reason":"Use Sleep (Host) to run desktop plug-ins for another device."}));
            }
            if name != "session-update" {return Err("Project hosting is independent of desktop transport".into());}
            if failure.is_some() {return Err("Hosting stopped before applying this update".into());}
            let result = project.update(host, value, interaction_busy);
            if result.as_ref().is_err_and(|error| error.starts_with(STORAGE_ERROR)) {
                failure = result.as_ref().err().cloned();
            }
            result
        });
        if let Some(error) = failure {return Err(error);}
        Ok(true)
    }

    fn toggle_relay(&mut self) {
        unsafe { ww_live_host_local(self.link.as_ptr()); }
        if self.relay.take().is_some() {return;}
        unsafe { ww_live_host_state(1); }
        match Relay::enable(&self.listener.pairing_url) {
            Ok(relay) => self.relay = Some(relay),
            Err(error) => {eprintln!("{error}");unsafe { ww_live_host_state(3); }},
        }
    }

    fn poll_relay(&mut self) {
        if let Some(link) = self.relay.as_ref().and_then(Relay::link).and_then(|link| CString::new(link).ok()) {
            unsafe { ww_live_host_link(link.as_ptr()); }
        }
        if self.relay.as_mut().is_some_and(Relay::failed) {
            self.relay = None;
            unsafe { ww_live_host_local(self.link.as_ptr()); ww_live_host_state(3); }
        }
    }
}

impl Drop for LiveHost {
    fn drop(&mut self) {
        unsafe { ww_live_host_end(); }
        let _ = host_audio::publish(Value::Null);
    }
}

impl LiveProject {
    fn archive_desktop(&mut self, revision: u64, completed: Option<u64>) -> Result<(), String> {
        if self.archive.as_ref().is_some_and(|worker| worker.is_finished()) {
            let saved = self.archive.take().unwrap().join().map_err(|_| "Desktop history writer stopped")??;
            host_audio::publish(saved.envelope)?;
            self.published_document = saved.document_revision;
            self.history = Some(saved.history);
        }
        if self.observed_document != revision {
            self.observed_document = revision;
            self.changed_at = Instant::now();
        }
        if completed != Some(revision) || self.published_document == revision || self.changed_at.elapsed() < DESKTOP_QUIET {
            return Ok(());
        }
        if let Some(mut history) = self.history.take() {
            // Current is atomically replaced by autosave. Hold this completed
            // revision's file so a later save cannot change what gets archived.
            let file = File::open(&self.path).map_err(|error| error.to_string())?;
            self.archive = Some(thread::Builder::new().name("mirror-history".into()).spawn(move || {
                history.commit_desktop_save(file)?;
                let envelope = envelope(&history)?;
                Ok(SavedRevision {history, document_revision:revision, envelope})
            }).map_err(|error| error.to_string())?);
        }
        Ok(())
    }

    fn update(&mut self, host: &mut Host, mut request: Value, interaction_busy: bool) -> Result<Value, String> {
        let waiting = || Ok(json!({"ok":false,"retryable":true,"error":WAITING}));
        let Some(history) = self.history.as_mut() else {return waiting();};
        if request["session_id"].as_str() != Some(&history.id) {return Err("This update belongs to another desktop project".into());}
        if request["revision"].as_u64() != Some(history.revision()) {return Err(STALE.into());}
        let revision = document_revision(host)?;
        if self.published_document != revision || interaction_busy || playing(host)? {return waiting();}
        if host.workstation.with(|state| Ok(project::shared_busy(state)))? {return waiting();}
        let restoring = request.get("restore_revision").is_some();
        let document = if restoring {
            let revision = request["restore_revision"].as_u64().ok_or("Invalid restore revision")?;
            serde_json::from_slice(&history.read(revision)?).map_err(|e| e.to_string())?
        } else {request["project"].take()};
        let bytes = serde_json::to_vec(&document).map_err(|e| e.to_string())?;
        if bytes.len() > LIMIT {return Err("Session exceeds the 64 MiB sync limit".into());}
        let expected = history.revision();
        let (revision, document_revision) = project::install_shared(&host.workstation, &document, revision, || {
            history.commit(expected, &bytes, if restoring {"restore"} else {"peer"})
                .map_err(|error| format!("{STORAGE_ERROR}: {error}"))
        })?;
        self.published_document = document_revision;
        // Keep the old source hash until Current actually reaches disk. The
        // next completed save is then recorded without creating a second edit.
        self.changed_at = Instant::now();
        let snapshot = envelope(history).map_err(|e| format!("{STORAGE_ERROR}: {e}"))?;
        host_audio::publish(snapshot).map_err(|e| format!("{STORAGE_ERROR}: {e}"))?;
        Ok(json!({"ok":true,"revision":revision,"session_id":history.id}))
    }
}

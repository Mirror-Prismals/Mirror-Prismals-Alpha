//! Serialized control/preparation access. This mutex is never acquired by the
//! native audio callback. Graphics only retains owned snapshots after unlocking.
use super::{SharedSnapshot, State};
use serde_json::Value;
use std::sync::{Arc, Mutex};
struct SerializedState(State);

/// The playback projection of WorkstationDataSystem.Snapshot. This is all the
/// transport needs even when a session has hours of unanalysed audio.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TransportSnapshot {
    pub revision: u64,
    pub timeline_zero_seconds: f64,
    pub desktop_audio: bool,
    pub varispeed: bool,
    pub can_prime_playback: bool,
}

impl State {
    pub(crate) fn document_revision(&self) -> u64 {
        self.revision
    }

    pub(crate) fn has_midi_track(&self, id: &str) -> bool {
        self.tracks.get(id).is_some_and(|track| track.kind == "midi")
    }

    pub(crate) fn transport_snapshot(&self, cached: Option<TransportSnapshot>) -> TransportSnapshot {
        if let Some(current) = cached.filter(|previous| previous.revision == self.revision) {
            return current;
        }
        use super::{document::Content, track_io::CcLane};
        let varispeed = super::varispeed::ENABLED && self.clips.values().any(|clip| {
            self.tracks.get(&clip.track).is_some_and(|track| track.cc_lane == CcLane::Varispeed)
                && match &clip.content {
                    Content::Cc3d { .. } => true,
                    Content::Cc { points, .. } => points.iter().any(|p| p.value != 0.5),
                    _ => false,
                }
        });
        TransportSnapshot {
            revision: self.revision,
            timeline_zero_seconds: self.timeline_zero_seconds,
            desktop_audio: self.tracks.values().any(|t| t.kind == "audio" && t.io.desktop_audio),
            varispeed,
            // Only ordinary audio clips with no live source may render
            // before the first capture arrives. Never stand in for a mic,
            // MIDI instrument, keyboard event or an armed monitor.
            can_prime_playback: !varispeed && !self.clips.is_empty() &&
                self.tracks.values().all(|t| t.kind == "audio" && !t.io.monitors_input()),
        }
    }
}
// SAFETY: all access is exclusive through Owner. Native plugin control/UI calls
// remain on their creating thread; the preparation worker only runs document
// capture/render operations. The worker returns its Owner in its join result,
// and Host joins it before releasing the main Owner and native editors.
unsafe impl Send for SerializedState {}
#[derive(Clone, Default)]
pub(crate) struct Owner(Arc<Mutex<SerializedState>>);
impl Default for SerializedState {
    fn default() -> Self {
        Self(State::default())
    }
}
impl Owner {
    pub fn with<R>(&self, f: impl FnOnce(&mut State) -> Result<R, String>) -> Result<R, String> {
        let mut state = self
            .0
            .lock()
            .map_err(|_| "audio document owner was poisoned")?;
        f(&mut state.0)
    }
    pub fn dispatch(&self, hook: &str, input: &Value) -> Result<Value, String> {
        self.dispatch_with_origin(hook, input).map(|(result, _)| result)
    }
    pub fn dispatch_with_origin(&self, hook: &str, input: &Value) -> Result<(Value, Option<f64>), String> {
        if hook == "Snapshot" && std::env::var("WORMWOOD_SNAPSHOT_UNCACHED").as_deref() != Ok("1") {
            // Keep the public Snapshot's undo barrier. Both waveform analysis
            // and the final owned JSON copy belong outside the owner lock.
            let draft = self.with(|s| {
                super::undo::sync_revision(s);
                Ok(s.snapshot_draft())
            })?;
            return Ok((self.finish_snapshot(draft)?.owned(), None));
        }
        self.with(|s| {
            let old = s.timeline_zero_seconds;
            let result = super::dispatch(s, hook, input)?;
            Ok((result, (old != s.timeline_zero_seconds).then_some(s.timeline_zero_seconds)))
        })
    }
    pub fn shared_snapshot(&self) -> Result<SharedSnapshot, String> {
        let draft = self.with(|s| Ok(s.snapshot_draft()))?;
        self.finish_snapshot(draft)
    }
    fn finish_snapshot(&self, draft: super::document::SnapshotDraft) -> Result<SharedSnapshot, String> {
        let (snapshot, pending) = draft.finish();
        if let Some(next) = pending {
            // Release the previous revision's potentially large JSON outside
            // the lock, too. A racing edit leaves this reader's result valid
            // but disqualifies it from becoming the new document's cache.
            drop(self.with(|s| Ok(s.publish_snapshot(next)))?);
        }
        Ok(snapshot)
    }
    pub fn export_active(&self) -> bool {
        self.with(|s| Ok(s.export_active())).unwrap_or(true)
    }
}

//! Cardinal's deterministic sample features and category scores.
//! One cancellable background worker decodes sources sequentially. The control
//! thread only accepts completed metadata; no file or PCM work enters callbacks.
//! On web, the engine already runs in a Web Worker: each refresh analyzes at
//! most one file there. A decode is bounded by the shared source-size ceiling,
//! not by a real-time deadline; audio worklets never perform this work.
use super::{drum_sample, playback::Source};
use crate::platform_profile::{CURRENT, Target};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Arc, OnceLock, atomic::{AtomicBool, Ordering}, mpsc},
    thread::{self, JoinHandle},
};

const WINDOW: usize = 1024;
const BINS: usize = 256;
const MAX_WINDOWS: usize = 12;
const MAX_ENTRIES: usize = 100_000;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Features {
    pub rms: f32,
    pub peak: f32,
    pub centroid: f32,
    pub low_ratio: f32,
    pub transient: f32,
    pub zcr: f32,
    pub confidence: f32,
}

struct SpectralKernel {
    hann: [f32; WINDOW],
    phases: Vec<(f64, f64)>,
}
fn spectral_kernel() -> &'static SpectralKernel {
    static KERNEL: OnceLock<SpectralKernel> = OnceLock::new();
    KERNEL.get_or_init(|| {
        // Keep Hann arithmetic in f32 and DFT phases in f64, as in Cardinal.
        let pi = std::f32::consts::PI;
        let hann = std::array::from_fn(|n| 0.5 - 0.5 * (2. * pi * n as f32 / (WINDOW - 1) as f32).cos());
        let phases = (1..BINS).flat_map(|bin| (0..WINDOW).map(move |n| {
            let phase = 2. * pi as f64 * bin as f64 * n as f64 / WINDOW as f64;
            (phase.cos(), phase.sin())
        })).collect();
        SpectralKernel { hann, phases }
    })
}

/// The first twelve seconds supply RMS/transients. The first twelve complete
/// 1024-frame windows supply the original 255-bin direct Fourier measurement.
pub(crate) fn analyze(source: &Source) -> Features {
    let mut out = Features::default();
    if source.channels == 0 || source.sample_rate == 0 || source.samples.is_empty() { return out; }
    let frames = source.samples.len() / source.channels;
    let limit = frames.min(source.sample_rate as usize * 12);
    if limit == 0 { return out; }
    let mut mono = Vec::with_capacity(limit.min(MAX_WINDOWS * WINDOW));
    let (mut sum2, mut delta) = (0_f64, 0_f64);
    let mut crossings = 0_usize;
    let mut previous = 0_f32;
    for i in 0..limit {
        let mut value = 0_f32;
        for channel in 0..source.channels { value += source.samples[i * source.channels + channel]; }
        value /= source.channels as f32;
        if mono.len() < MAX_WINDOWS * WINDOW { mono.push(value); }
        out.peak = out.peak.max(value.abs());
        sum2 += value as f64 * value as f64;
        if i > 0 {
            delta += (value - previous).abs() as f64;
            crossings += usize::from((value >= 0.) != (previous >= 0.));
        }
        previous = value;
    }
    out.rms = (sum2 / limit as f64).sqrt() as f32;
    out.transient = (delta / limit as f64) as f32 / out.rms.max(0.001);
    out.zcr = crossings as f32 / limit as f32;
    let windows = MAX_WINDOWS.min(limit / WINDOW);
    if windows == 0 { return out; }
    let kernel = spectral_kernel();
    let (mut magnitude_sum, mut weighted_sum, mut low_sum) = (0_f64, 0_f64, 0_f64);
    for window in 0..windows {
        for bin in 1..BINS {
            let (mut real, mut imaginary) = (0_f64, 0_f64);
            for n in 0..WINDOW {
                let value = mono[window * WINDOW + n] * kernel.hann[n];
                let (cos, sin) = kernel.phases[(bin - 1) * WINDOW + n];
                real += value as f64 * cos;
                imaginary -= value as f64 * sin;
            }
            let magnitude = (real * real + imaginary * imaginary).sqrt();
            let hz = bin as f64 * source.sample_rate as f64 / WINDOW as f64;
            magnitude_sum += magnitude;
            weighted_sum += magnitude * hz;
            if hz < 220. { low_sum += magnitude; }
        }
    }
    if magnitude_sum > 0. {
        out.centroid = (weighted_sum / magnitude_sum) as f32;
        out.low_ratio = (low_sum / magnitude_sum) as f32;
    }
    out
}

/// No trained model is substituted for the source's filename/acoustic rules.
/// User corrections are applied by the owning Sample Galaxy state.
pub(crate) fn classify(filename: &str, features: &Features, duration: f32) -> (usize, f32) {
    let name = filename.to_ascii_lowercase();
    let hints: [&[&str]; 5] = [
        &["kick", "snare", "clap", "hat", "drum", "perc", "rim", "tom"],
        &["bass", "808", "sub"], &["vox", "vocal", "voice", "chant", "acapella"],
        &["pad", "lead", "keys", "piano", "guitar", "synth", "arp", "chord", "melody"],
        &["fx", "riser", "impact", "sweep", "noise", "foley", "texture"],
    ];
    let mut score = hints.map(|words| if words.iter().any(|word| name.contains(word)) { 5_f32 } else { 0. });
    score[0] += (features.transient * 1.8).clamp(0., 3.) + if duration < 1.2 { 1.3 } else { 0. };
    score[1] += features.low_ratio * 4.5 + if features.centroid < 650. { 1. } else { 0. };
    score[2] += if features.centroid > 500. && features.centroid < 3200. { 1.2 } else { 0. }
        + if features.zcr > 0.03 && features.zcr < 0.18 { 0.8 } else { 0. };
    score[3] += if features.transient < 1.3 { 1. } else { 0. } + if duration > 1. { 0.8 } else { 0. };
    score[4] += if features.zcr > 0.15 { 1.2 } else { 0. } + if features.centroid > 3500. { 1.2 } else { 0. };
    let (mut best, mut second) = (0, 1);
    for i in 1..5 { if score[i] > score[best] { best = i; } }
    for i in 0..5 { if i != best && (second == best || score[i] > score[second]) { second = i; } }
    (best, (0.52 + (score[best] - score[second]) * 0.09).clamp(0.52, 0.96))
}

fn metadata(entry: &Value, source: &Source) -> Value {
    let frames = source.samples.len() / source.channels;
    let duration = frames as f32 / source.sample_rate as f32;
    let mut features = analyze(source);
    let (kind, confidence) = classify(entry["name"].as_str().unwrap_or(""), &features, duration);
    features.confidence = confidence;
    json!({"kind":kind,"duration":duration,"centroid":features.centroid,
        "features":{"rms":features.rms,"peak":features.peak,"centroid":features.centroid,
            "low_ratio":features.low_ratio,"transient":features.transient,"zcr":features.zcr,
            "confidence":features.confidence}})
}

/// Preserve Cardinal's pixel-column lookup, including its f32 division and
/// multiplication before truncation. A reduced waveform envelope cannot do so.
fn waveform_columns(source: &Source, width: f32) -> Value {
    if source.channels == 0 || source.samples.is_empty() {
        return json!({"width":width,"columns":[]});
    }
    let frames = source.samples.len() / source.channels;
    let columns: Vec<[f32; 2]> = (0..width as usize).step_by(3).map(|px| {
        let frame = ((px as f32 / width * frames as f32) as usize).min(frames - 1);
        [px as f32, source.samples[frame * source.channels].abs()]
    }).collect();
    json!({"width":width,"columns":columns})
}

// Library signatures already include size and modification time. No filesystem
// metadata call is needed on the presentation/control thread.
fn signature(entry: &Value) -> Option<String> {
    let path = entry["path"].as_str()?;
    if path.is_empty() || path.len() > 4096 { return None; }
    Some(json!([path, entry["bytes"], entry["modified"]]).to_string())
}
struct Completed { signature: String, result: Result<Value, String> }
struct Worker {
    cancel: Arc<AtomicBool>,
    receiver: mpsc::Receiver<Completed>,
    thread: JoinHandle<()>,
}

#[derive(Clone, PartialEq)]
struct WaveformRequest { signature: String, path: String, width: f32 }
struct WaveformResult { request: WaveformRequest, result: Result<Value, String> }
struct WaveformWorker {
    sender: mpsc::SyncSender<Option<WaveformRequest>>,
    receiver: mpsc::Receiver<WaveformResult>,
    cancel: Arc<AtomicBool>,
    _thread: JoinHandle<()>,
}

#[derive(Default)]
pub(crate) struct Analysis {
    pub entries: Vec<Value>,
    catalog: Vec<Value>,
    wanted: std::collections::BTreeSet<String>,
    cache: BTreeMap<String, Result<Value, String>>,
    worker: Option<Worker>,
    waveform_desired: Option<WaveformRequest>,
    waveform_sent: Option<WaveformRequest>,
    waveform_worker: Option<WaveformWorker>,
    local_waveform_source: Option<(String, Source)>,
}
impl Analysis {
    pub(crate) fn pending(&self) -> bool {
        self.worker.is_some() || self.catalog.iter().filter_map(signature).any(|key| !self.cache.contains_key(&key))
    }
    pub(crate) fn errors(&self) -> usize { self.cache.values().filter(|result| result.is_err()).count() }
    pub(crate) fn progress(&self) -> (usize, usize) { (self.cache.len(), self.wanted.len()) }

    /// Request exact columns only for the selected sample at the current panel
    /// width. The worker retains one decoded source, so resizing does not reread
    /// the file or place all library PCM/waveform arrays in presentation state.
    pub(crate) fn request_waveform(&mut self, selection: Option<(String, f32)>) -> Result<(), String> {
        self.request_waveform_on(selection, CURRENT)
    }

    fn request_waveform_on(&mut self, selection: Option<(String, f32)>, profile: Target) -> Result<(), String> {
        let desired = selection.and_then(|(path, width)| {
            if !width.is_finite() || !(1.0..=65536.).contains(&width) { return None; }
            let entry = self.catalog.iter().find(|entry| entry["path"].as_str() == Some(&path))?;
            Some(WaveformRequest { signature:signature(entry)?, path, width })
        });
        if self.waveform_desired != desired {
            if let Some(previous) = &self.waveform_desired {
                if let Some(Ok(cached)) = self.cache.get_mut(&previous.signature) {
                    cached.as_object_mut().map(|object| object.remove("waveform_columns"));
                }
                for entry in &mut self.entries {
                    if entry["path"].as_str() == Some(&previous.path) {
                        entry.as_object_mut().map(|object| object.remove("waveform_columns"));
                    }
                }
            }
            self.waveform_desired = desired;
        }
        if profile == Target::Web {
            // The engine Web Worker is the execution owner. No unsupported
            // std::thread spawn or work on the audio-worklet callback is used.
            if self.waveform_desired != self.waveform_sent {
                self.waveform_sent = self.waveform_desired.clone();
                if let Some(request) = self.waveform_desired.clone() {
                    if self.local_waveform_source.as_ref().is_none_or(|(key, _)| *key != request.signature) {
                        let source = drum_sample::read_timeline(Path::new(&request.path))?;
                        self.local_waveform_source = Some((request.signature.clone(), source));
                    }
                    let columns = waveform_columns(&self.local_waveform_source.as_ref().unwrap().1, request.width);
                    self.publish_columns(&request, columns);
                } else { self.local_waveform_source = None; }
            }
            return Ok(());
        }
        if self.waveform_worker.is_none() && self.waveform_desired.is_some() {
            self.start_waveform()?;
        }
        let completed: Vec<_> = self.waveform_worker.as_ref().map(|worker| worker.receiver.try_iter().collect()).unwrap_or_default();
        for completed in completed {
            if Some(&completed.request) != self.waveform_desired.as_ref() { continue; }
            self.publish_columns(&completed.request, completed.result?);
        }
        if let Some(worker) = &self.waveform_worker {
            if self.waveform_desired != self.waveform_sent {
                match worker.sender.try_send(self.waveform_desired.clone()) {
                    Ok(()) => self.waveform_sent = self.waveform_desired.clone(),
                    Err(mpsc::TrySendError::Full(_)) => {}, // Retry the latest selection on the next frame.
                    Err(mpsc::TrySendError::Disconnected(_)) => return Err("Sample Galaxy waveform worker stopped".into()),
                }
            }
        }
        Ok(())
    }

    fn publish_columns(&mut self, request: &WaveformRequest, columns: Value) {
        if let Some(Ok(cached)) = self.cache.get_mut(&request.signature) {
            cached["waveform_columns"] = columns.clone();
        }
        for entry in &mut self.entries {
            if signature(entry).as_ref() == Some(&request.signature) {
                entry["waveform_columns"] = columns.clone();
            }
        }
    }

    fn start_waveform(&mut self) -> Result<(), String> {
        let (sender, requests) = mpsc::sync_channel::<Option<WaveformRequest>>(1);
        let (results, receiver) = mpsc::sync_channel(2);
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let thread = thread::Builder::new().name("sample-galaxy-waveform".into()).spawn(move || {
            let mut source: Option<(String, Source)> = None;
            while let Ok(mut request) = requests.recv() {
                if worker_cancel.load(Ordering::Acquire) { break; }
                for next in requests.try_iter() { request = next; }
                let Some(request) = request else { source = None; continue; };
                let decoded = if source.as_ref().is_none_or(|(signature, _)| *signature != request.signature) {
                    drum_sample::read_timeline(Path::new(&request.path)).map(|decoded| {
                        source = Some((request.signature.clone(), decoded));
                    })
                } else { Ok(()) };
                if worker_cancel.load(Ordering::Acquire) { break; }
                let result = decoded.map(|()| waveform_columns(&source.as_ref().unwrap().1, request.width));
                if results.send(WaveformResult { request, result }).is_err() { break; }
            }
        }).map_err(|error| format!("Sample Galaxy waveform worker: {error}"))?;
        self.waveform_worker = Some(WaveformWorker { sender, receiver, cancel, _thread:thread });
        Ok(())
    }

    /// Accept a new scan and consume at most 64 already-completed results.
    /// Native decoding is sequential, with at most eight results awaiting
    /// pickup. Web performs at most one decode in its existing engine worker.
    pub(crate) fn refresh(&mut self, entries: &[Value]) -> Result<(), String> {
        self.refresh_on(entries, CURRENT)
    }

    fn refresh_on(&mut self, entries: &[Value], profile: Target) -> Result<(), String> {
        let entries = &entries[..entries.len().min(MAX_ENTRIES)];
        let mut changed = false;
        if self.catalog != entries {
            self.catalog = entries.to_vec();
            self.wanted = self.catalog.iter().filter_map(signature).collect();
            self.cache.retain(|key, _| self.wanted.contains(key));
            if let Some(worker) = &self.worker { worker.cancel.store(true, Ordering::Release); }
            changed = true;
        }
        if profile == Target::Web {
            if let Some((key, entry)) = self.catalog.iter().find_map(|entry| {
                let key = signature(entry)?;
                (!self.cache.contains_key(&key)).then(|| (key, entry.clone()))
            }) {
                let result = drum_sample::read_timeline(Path::new(entry["path"].as_str().unwrap()))
                    .map(|source| metadata(&entry, &source));
                self.cache.insert(key, result);
                changed = true;
            }
        } else {
        if let Some(worker) = &self.worker {
            for _ in 0..64 {
                match worker.receiver.try_recv() {
                    Ok(completed) => {
                        if self.wanted.contains(&completed.signature) {
                            self.cache.insert(completed.signature, completed.result);
                            changed = true;
                        }
                    }
                    Err(mpsc::TryRecvError::Empty | mpsc::TryRecvError::Disconnected) => break,
                }
            }
        }
        if self.worker.as_ref().is_some_and(|worker| worker.thread.is_finished()) {
            let worker = self.worker.take().unwrap();
            // is_finished prevents joining an active decode on the control thread.
            worker.thread.join().map_err(|_| "Sample Galaxy analysis worker panicked")?;
            // The final send may race the first drain; keep every completed item.
            for completed in worker.receiver.try_iter() {
                if self.wanted.contains(&completed.signature) {
                    self.cache.insert(completed.signature, completed.result);
                    changed = true;
                }
            }
        }
        if self.worker.is_none() {
            let jobs: Vec<_> = self.catalog.iter().filter_map(|entry| {
                let key = signature(entry)?;
                (!self.cache.contains_key(&key)).then(|| (key, entry.clone()))
            }).collect();
            if !jobs.is_empty() { self.start(jobs)?; }
        }
        }
        if changed {
            self.entries = self.catalog.iter().filter_map(|entry| {
                let key = signature(entry)?;
                let details = self.cache.get(&key)?.as_ref().ok()?;
                let mut enriched = entry.clone();
                for (field, value) in details.as_object()? { enriched[field] = value.clone(); }
                Some(enriched)
            }).collect();
        }
        Ok(())
    }

    fn start(&mut self, jobs: Vec<(String, Value)>) -> Result<(), String> {
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let (sender, receiver) = mpsc::sync_channel(8);
        let thread = thread::Builder::new().name("sample-galaxy-analysis".into()).spawn(move || {
            for (signature, entry) in jobs {
                if worker_cancel.load(Ordering::Acquire) { break; }
                let result = drum_sample::read_timeline(Path::new(entry["path"].as_str().unwrap()))
                    .map(|source| metadata(&entry, &source));
                let mut completed = Completed { signature, result };
                loop {
                    if worker_cancel.load(Ordering::Acquire) { return; }
                    match sender.try_send(completed) {
                        Ok(()) => break,
                        Err(mpsc::TrySendError::Disconnected(_)) => return,
                        Err(mpsc::TrySendError::Full(value)) => {
                            completed = value;
                            thread::sleep(std::time::Duration::from_millis(1));
                        }
                    }
                }
            }
        }).map_err(|error| format!("Sample Galaxy analysis worker: {error}"))?;
        self.worker = Some(Worker { cancel, receiver, thread });
        Ok(())
    }
}
impl Drop for Analysis {
    fn drop(&mut self) {
        if let Some(worker) = &self.worker { worker.cancel.store(true, Ordering::Release); }
        if let Some(worker) = &self.waveform_worker { worker.cancel.store(true, Ordering::Release); }
        // Do not join a decoder while closing a UI. It owns its data and observes
        // cancellation between files/bounded queue sends; the receiver is dropped.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn source(samples: Vec<f32>, channels: usize) -> Source {
        Source { sample_rate: 8000, channels, samples: samples.into() }
    }
    #[test]
    fn opposite_stereo_channels_cancel_before_feature_measurement() {
        let samples = (0..2048).flat_map(|i| { let value = if i % 2 == 0 { 0.5 } else { -0.5 }; [value, -value] }).collect();
        let features = analyze(&source(samples, 2));
        assert_eq!((features.rms, features.peak, features.transient, features.zcr, features.centroid, features.low_ratio), (0., 0., 0., 0., 0., 0.));
    }
    #[test]
    fn waveform_features_match_the_original_cpp_reference() {
        // Golden values obtained by compiling the unchanged Cardinal analyze()
        // function against this exact 4096-frame, 8 kHz sawtooth fixture.
        let values = (0..4096).map(|i| ((i % 64) as f32 - 32.) / 64.).collect();
        let f = analyze(&source(values, 1));
        let actual = [f.rms, f.peak, f.centroid, f.low_ratio, f.transient, f.zcr];
        let reference = [0.288745612_f32, 0.5, 581.152649, 0.298049003, 0.105703399, 0.0310058594];
        for (actual, reference) in actual.into_iter().zip(reference) {
            assert!((actual - reference).abs() <= reference.abs().max(1.) * 0.000001);
        }
    }
    #[test]
    fn sidebar_columns_use_the_original_frames_at_fractional_width() {
        // Frame indices from Cardinal's original buildUi() loop, compiled as
        // C++ against a 10,240-frame source and a 91.125-pixel inner width.
        let reference = [0,337,674,1011,1348,1685,2022,2359,2696,3034,3371,
            3708,4045,4382,4719,5056,5393,5731,6068,6405,6742,7079,7416,
            7753,8090,8427,8765,9102,9439,9776,10113];
        let samples = (0..10240).flat_map(|i| [-(i as f32) / 16384., 0.99]).collect();
        let columns = waveform_columns(&source(samples, 2), 91.125);
        let columns = columns["columns"].as_array().unwrap();
        assert_eq!(columns.len(), reference.len());
        for (i, (column, frame)) in columns.iter().zip(reference).enumerate() {
            assert_eq!(column[0].as_f64(), Some((i * 3) as f64));
            assert_eq!(column[1], json!(frame as f32 / 16384.));
        }
    }
    #[test]
    fn selected_waveform_resize_reuses_the_worker_owned_source() {
        struct Folder(std::path::PathBuf);
        impl Drop for Folder { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let folder = Folder(std::env::temp_dir().join(format!("sample-galaxy-waveform-{}-{nonce}", std::process::id())));
        std::fs::create_dir(&folder.0).unwrap();
        let path = folder.0.join("sample.wav");
        let samples: Vec<f32> = (0..2048).map(|i| (i % 64) as f32 / 64.).collect();
        let data: Vec<u8> = samples.iter().flat_map(|value| value.to_le_bytes()).collect();
        let mut wave = Vec::new();
        wave.extend(b"RIFF"); wave.extend((36 + data.len() as u32).to_le_bytes()); wave.extend(b"WAVEfmt ");
        wave.extend(16_u32.to_le_bytes()); wave.extend(3_u16.to_le_bytes()); wave.extend(1_u16.to_le_bytes());
        wave.extend(8000_u32.to_le_bytes()); wave.extend(32000_u32.to_le_bytes());
        wave.extend(4_u16.to_le_bytes()); wave.extend(32_u16.to_le_bytes());
        wave.extend(b"data"); wave.extend((data.len() as u32).to_le_bytes()); wave.extend(data);
        std::fs::write(&path, &wave).unwrap();
        let entry = json!({"path":path,"name":"sample.wav","bytes":wave.len(),"modified":"1"});
        let key = signature(&entry).unwrap();
        let mut analysis = Analysis::default();
        analysis.catalog = vec![entry.clone()]; analysis.entries = vec![entry];
        analysis.wanted.insert(key.clone()); analysis.cache.insert(key, Ok(json!({"kind":0})));
        let path = path.to_string_lossy().into_owned();
        for width in [91.125_f32, 123.5] {
            let start = std::time::Instant::now();
            loop {
                analysis.request_waveform(Some((path.clone(), width))).unwrap();
                if analysis.entries[0]["waveform_columns"]["width"].as_f64() == Some(width as f64) { break; }
                assert!(start.elapsed() < std::time::Duration::from_secs(2), "Waveform worker did not complete");
                thread::sleep(std::time::Duration::from_millis(1));
            }
            let expected = waveform_columns(&source(samples.clone(), 1), width);
            assert_eq!(analysis.entries[0]["waveform_columns"], expected);
            if width == 91.125 { std::fs::remove_file(&path).unwrap(); }
        }
    }
    #[test]
    fn web_engine_worker_advances_one_source_per_turn_and_reuses_selected_pcm() {
        struct Folder(std::path::PathBuf);
        impl Drop for Folder { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let folder = Folder(std::env::temp_dir().join(format!("sample-galaxy-web-{}-{nonce}", std::process::id())));
        std::fs::create_dir(&folder.0).unwrap();
        let samples: Vec<f32> = (0..512).map(|i| (i % 64) as f32 / 64.).collect();
        let data: Vec<u8> = samples.iter().flat_map(|value| value.to_le_bytes()).collect();
        let mut wave = Vec::new();
        wave.extend(b"RIFF"); wave.extend((36 + data.len() as u32).to_le_bytes()); wave.extend(b"WAVEfmt ");
        wave.extend(16_u32.to_le_bytes()); wave.extend(3_u16.to_le_bytes()); wave.extend(1_u16.to_le_bytes());
        wave.extend(8000_u32.to_le_bytes()); wave.extend(32000_u32.to_le_bytes());
        wave.extend(4_u16.to_le_bytes()); wave.extend(32_u16.to_le_bytes());
        wave.extend(b"data"); wave.extend((data.len() as u32).to_le_bytes()); wave.extend(data);
        let entries: Vec<Value> = (0..3).map(|i| {
            let path = folder.0.join(format!("kick-{i}.wav"));
            std::fs::write(&path, &wave).unwrap();
            json!({"path":path,"name":format!("kick-{i}.wav"),"bytes":wave.len(),"modified":"1"})
        }).collect();
        let mut analysis = Analysis::default();
        for completed in 1..=3 {
            analysis.refresh_on(&entries, Target::Web).unwrap();
            assert_eq!(analysis.progress(), (completed, 3));
            assert_eq!(analysis.entries.len(), completed);
            assert!(analysis.worker.is_none());
            assert_eq!(analysis.pending(), completed < 3);
        }
        let path = entries[0]["path"].as_str().unwrap().to_owned();
        analysis.request_waveform_on(Some((path.clone(), 91.125)), Target::Web).unwrap();
        assert_eq!(analysis.entries[0]["waveform_columns"], waveform_columns(&source(samples.clone(), 1), 91.125));
        assert!(analysis.waveform_worker.is_none());
        std::fs::remove_file(&path).unwrap();
        analysis.request_waveform_on(Some((path, 123.5)), Target::Web).unwrap();
        assert_eq!(analysis.entries[0]["waveform_columns"], waveform_columns(&source(samples, 1), 123.5));
        analysis.request_waveform_on(None, Target::Web).unwrap();
        assert!(analysis.local_waveform_source.is_none());
    }
    #[test]
    fn only_first_twelve_seconds_contribute_to_features() {
        let mut samples = vec![0.; 8000 * 12];
        samples.extend(vec![0.75; 4000]);
        let features = analyze(&source(samples, 1));
        assert_eq!(features.peak, 0.);
        assert_eq!(features.rms, 0.);
        assert_eq!(features.centroid, 0.);
    }
    #[test]
    fn names_acoustics_and_first_highest_score_determine_categories() {
        let neutral = Features { centroid: 1500., transient: 1., zcr: 0.1, low_ratio: 0.1, ..Default::default() };
        for (name, kind) in [("Kick.wav", 0), ("SUB.wav", 1), ("voice.wav", 2), ("PIANO.wav", 3), ("riser.wav", 4)] {
            assert_eq!(classify(name, &neutral, 2.).0, kind);
        }
        let low = Features { centroid: 100., low_ratio: 0.95, ..Default::default() };
        assert_eq!(classify("unnamed.wav", &low, 2.).0, 1);
        assert!((classify("unnamed.wav", &low, 2.).1 - 0.83275).abs() < 0.000001);
    }
    #[test]
    fn unchanged_metadata_does_not_decode_again_and_removed_files_disappear() {
        let entry = json!({"path":"/reference.wav","name":"reference.wav","bytes":10,"modified":"1"});
        let key = signature(&entry).unwrap();
        let mut analysis = Analysis::default();
        analysis.catalog = vec![entry.clone()];
        analysis.wanted.insert(key.clone());
        analysis.cache.insert(key, Ok(json!({"kind":1,"duration":2.,"features":{"centroid":100.}})));
        analysis.refresh(&[entry]).unwrap();
        assert!(!analysis.pending());
        assert!(analysis.worker.is_none());
        analysis.refresh(&[]).unwrap();
        assert!(analysis.entries.is_empty());
        assert!(analysis.cache.is_empty());
    }
    #[test]
    fn changed_catalog_rejects_stale_results_without_waiting_for_decode() {
        let old = json!({"path":"/same.wav","name":"same.wav","bytes":10,"modified":"1"});
        let current = json!({"path":"/same.wav","name":"same.wav","bytes":20,"modified":"2"});
        let cancel = Arc::new(AtomicBool::new(false));
        let (send, receive) = mpsc::sync_channel(8);
        let (finish, waiting) = mpsc::channel();
        send.send(Completed { signature:signature(&old).unwrap(), result:Ok(json!({"kind":0})) }).unwrap();
        let handle = thread::spawn(move || { waiting.recv().unwrap(); });
        let mut analysis = Analysis::default();
        analysis.catalog = vec![old];
        analysis.cache.insert(signature(&current).unwrap(), Ok(json!({"kind":2,"duration":3.})));
        analysis.worker = Some(Worker { cancel:cancel.clone(), receiver:receive, thread:handle });
        analysis.refresh(&[current]).unwrap();
        assert!(cancel.load(Ordering::Acquire));
        assert_eq!(analysis.entries[0]["kind"], 2);
        assert_eq!(analysis.cache.len(), 1);
        // refresh() returned while the old worker was deliberately still busy.
        finish.send(()).unwrap();
    }
}

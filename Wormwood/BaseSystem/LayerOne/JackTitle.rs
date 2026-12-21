//! Title producer feeds the ordinary JACK process callback. Only this worker reads files.
use super::{Ordering, Session};
use std::{
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU32, AtomicU64},
        mpsc,
    },
    thread,
    time::Duration,
};
type Result<T> = std::result::Result<T, String>;
const N: usize = 960;
const CAP: usize = 65536;
// One producer and one JACK reader. Each atomic packs a stereo i16 frame.
pub(super) struct Ring {
    pub(super) playing: std::sync::atomic::AtomicBool,
    frames: Box<[AtomicU32]>,
    write: AtomicU64,
    read: AtomicU64,
    short: AtomicU64,
}
impl Ring {
    pub(super) fn new() -> Self {
        Self {
            playing: false.into(),
            frames: (0..CAP).map(|_| AtomicU32::new(0)).collect(),
            write: 0.into(),
            read: 0.into(),
            short: 0.into(),
        }
    }
    fn available(&self) -> usize {
        self.write
            .load(Ordering::Acquire)
            .wrapping_sub(self.read.load(Ordering::Acquire)) as usize
    }
    pub(super) fn push(&self, v: &[u32]) {
        let w = self.write.load(Ordering::Relaxed);
        for (i, x) in v.iter().enumerate() {
            self.frames[(w as usize + i) % CAP].store(*x, Ordering::Relaxed)
        }
        self.write.store(w + v.len() as u64, Ordering::Release)
    }
    pub(super) fn drain(&self, left: &mut [f32], right: &mut [f32]) {
        let r = self.read.load(Ordering::Relaxed);
        let n = left
            .len()
            .min((self.write.load(Ordering::Acquire) - r) as usize);
        for i in 0..n {
            let v = self.frames[(r as usize + i) % CAP].load(Ordering::Relaxed);
            left[i] = v as i16 as f32 / 32768.;
            right[i] = (v >> 16) as i16 as f32 / 32768.;
        }
        if n < left.len() {
            left[n..].fill(0.);
            right[n..].fill(0.);
            self.short.fetch_add(1, Ordering::Relaxed);
        }
        self.read.store(r + n as u64, Ordering::Release)
    }
}
struct Producer {
    mix: Mixer,
    buf: [i16; N],
    pos: usize,
    phase: u64,
    pair: [[i16; 2]; 2],
}
impl Producer {
    fn next(&mut self) -> Result<[i16; 2]> {
        if self.pos == N {
            self.mix.render(&mut self.buf)?;
            self.pos = 0;
        }
        let i = self.pos;
        self.pos += 2;
        Ok([self.buf[i], self.buf[i + 1]])
    }
    fn new(paths: Vec<PathBuf>) -> Result<Self> {
        let mut p = Self {
            mix: Mixer::default(),
            buf: [0; N],
            pos: N,
            phase: 0,
            pair: [[0; 2]; 2],
        };
        p.mix.playlist(paths)?;
        p.pair = [p.next()?, p.next()?];
        Ok(p)
    }
    fn fill(&mut self, q: &Ring, rate: u64) -> Result<()> {
        let mut block = [0u32; 480];
        while q.available() < (rate as usize / 4).min(CAP - 480) {
            for v in &mut block {
                let [a, b] = self.pair;
                let mut packed = 0;
                for i in 0..2 {
                    let x = (a[i] as i64 * (rate - self.phase) as i64
                        + b[i] as i64 * self.phase as i64)
                        / rate as i64;
                    packed |= (x as u16 as u32) << (16 * i);
                }
                *v = packed;
                self.phase += 48000;
                while self.phase >= rate {
                    self.phase -= rate;
                    self.pair = [self.pair[1], self.next()?];
                }
            }
            q.push(&block);
        }
        Ok(())
    }
}

// Keep the client, native library, and owned server on the application thread.
// The file worker owns only its producer and ring. No JACK close or join on world selection.
struct Active {
    session: Session,
    queue: Arc<Ring>,
    stop: Option<mpsc::Sender<()>>,
    root: PathBuf,
}
thread_local! {static ACTIVE:std::cell::RefCell<Option<Active>>=const{std::cell::RefCell::new(None)};}
fn pause(active: &mut Active) -> Result<()> {
    let session = &active.session;
    let rate = session.rate;
    let root = &active.root;
    let q = &active.queue;
    if !q.playing.swap(false, Ordering::AcqRel) {
        return Ok(());
    }
    active.stop.take();
    eprintln!(
        "JACK title paused; retaining server {}",
        session.server_name
    );
    if let Some(cb) = session.callback.as_ref() {
        let data = serde_json::json!({"server":session.server_name,"sample_rate_hz":rate,"period":session.size,"frames":q.read.load(Ordering::Relaxed),"queue_underruns":q.short.load(Ordering::Relaxed),"xruns":cb.xruns.load(Ordering::Relaxed).saturating_sub(session.start_xruns),"monitor_peak":f32::from_bits(cb.peak.load(Ordering::Relaxed))});
        std::fs::write(root.join("title-jack.json"), data.to_string())
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub(in super::super) fn take_session(entity: u64, audicle: u64) -> Option<Session> {
    let mut state = ACTIVE.with(|slot| slot.borrow_mut().take())?;
    if let Err(e) = pause(&mut state) {
        eprintln!("Title telemetry: {e}");
    }
    let mut session = state.session;
    session.entity = entity;
    session.audicle = audicle;
    if let Some(cb) = &session.callback {
        cb.peak.store(0, Ordering::Relaxed);
        cb.callbacks.store(0, Ordering::Relaxed);
    }
    eprintln!("JACK game adopted title server {}", session.server_name);
    Some(session)
}
pub(crate) fn command(value: &serde_json::Value) -> Result<()> {
    let paths = value.as_array().ok_or("Expected title playlist")?;
    if paths.is_empty() {
        return ACTIVE.with(|slot| match slot.borrow_mut().as_mut() {
            Some(a) => pause(a),
            None => Ok(()),
        });
    }
    let mut list = Vec::new();
    for v in paths {
        let mut p = PathBuf::from(v.as_str().ok_or("invalid title track")?);
        if p.extension().is_some_and(|x| x == "opus") {
            p.set_extension("opus.wav");
        }
        list.push(p);
    }
    let mut producer = Producer::new(list)?;
    let root = std::env::var_os("WORMWOOD_OUTPUT_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("Mirror"));
    let q = Arc::new(Ring::new());
    let mut session = Session::prepare_inner(&root, 0, 0, Some(q.clone()))?;
    let rate = session.rate as u64;
    producer.fill(&q, rate)?;
    let (stop, rx) = mpsc::channel::<()>();
    let writer = q.clone();
    thread::Builder::new()
        .name("title-pcm".into())
        .spawn(move || {
            while matches!(
                rx.recv_timeout(Duration::from_millis(5)),
                Err(mpsc::RecvTimeoutError::Timeout)
            ) {
                if let Err(e) = producer.fill(&writer, rate) {
                    eprintln!("JACK title read failed: {e}");
                    break;
                }
            }
        })
        .map_err(|e| e.to_string())?;
    session.start_xruns = session
        .callback
        .as_ref()
        .unwrap()
        .xruns
        .load(Ordering::Relaxed);
    q.playing.store(true, Ordering::Release);
    ACTIVE.with(|slot| {
        slot.replace(Some(Active {
            session,
            queue: q,
            stop: Some(stop),
            root,
        }))
    });
    Ok(())
}
struct Track {
    input: BufReader<File>,
    remaining: u32,
}
impl Track {
    fn open(path: &PathBuf) -> Result<Self> {
        let mut f =
            BufReader::new(File::open(path).map_err(|e| format!("{}: {e}", path.display()))?);
        let mut head = [0; 12];
        f.read_exact(&mut head).map_err(|e| e.to_string())?;
        if &head[..4] != b"RIFF" || &head[8..] != b"WAVE" {
            return Err("Expected WAVE".into());
        }
        let mut ok = false;
        for _ in 0..128 {
            let mut h = [0; 8];
            f.read_exact(&mut h).map_err(|e| e.to_string())?;
            let size = u32::from_le_bytes(h[4..].try_into().unwrap());
            let mut skip = size as i64 + (size % 2) as i64;
            if &h[..4] == b"fmt " && size >= 16 {
                let mut fmt = [0; 16];
                f.read_exact(&mut fmt).map_err(|e| e.to_string())?;
                skip -= 16;
                ok = fmt == [1, 0, 2, 0, 128, 187, 0, 0, 0, 238, 2, 0, 4, 0, 16, 0];
            } else if &h[..4] == b"data" && ok && size >= 4 && size % 4 == 0 {
                return Ok(Self {
                    input: f,
                    remaining: size,
                });
            }
            f.seek(SeekFrom::Current(skip)).map_err(|e| e.to_string())?;
        }
        Err("Expected stereo PCM16 at 48 kHz".into())
    }
}
#[derive(Default)]
struct Mixer {
    paths: Vec<PathBuf>,
    index: usize,
    track: Option<Track>,
}
impl Mixer {
    fn playlist(&mut self, paths: Vec<PathBuf>) -> Result<()> {
        let track = paths.first().map(Track::open).transpose()?;
        self.paths = paths;
        self.track = track;
        self.index = 0;
        Ok(())
    }
    fn render(&mut self, out: &mut [i16; N]) -> Result<()> {
        let mut raw = [0u8; N * 2];
        let mut pos = 0;
        while pos < raw.len() {
            let Some(t) = self.track.as_mut() else { break };
            if t.remaining == 0 {
                self.index = (self.index + 1) % self.paths.len();
                self.track = Some(Track::open(&self.paths[self.index])?);
                continue;
            }
            let n = (t.remaining as usize).min(raw.len() - pos);
            t.input
                .read_exact(&mut raw[pos..pos + n])
                .map_err(|e| e.to_string())?;
            t.remaining -= n as u32;
            pos += n;
        }
        for (i, x) in out.iter_mut().enumerate() {
            let v = i16::from_le_bytes([raw[2 * i], raw[2 * i + 1]]) as f32 * 0.55;
            *x = v.round() as i16;
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn short_track(name: &str, samples: &[i16]) -> std::path::PathBuf {
        let path =
            std::env::temp_dir().join(format!("mirror-audio-{}-{name}.wav", std::process::id()));
        let mut data = b"RIFF".to_vec();
        data.extend((36 + samples.len() as u32 * 2).to_le_bytes());
        data.extend(b"WAVEfmt ");
        data.extend([
            16, 0, 0, 0, 1, 0, 2, 0, 128, 187, 0, 0, 0, 238, 2, 0, 4, 0, 16, 0,
        ]);
        data.extend(b"data");
        data.extend((samples.len() as u32 * 2).to_le_bytes());
        for s in samples {
            data.extend(s.to_le_bytes())
        }
        std::fs::write(&path, data).unwrap();
        path
    }
    #[test]
    fn playlist_wrap_and_stereo_gain() {
        let a = short_track("a", &[2000, -2000]);
        let b = short_track("b", &[-600, 600]);
        let mut m = Mixer::default();
        m.playlist(vec![a.clone(), b.clone()]).unwrap();
        let mut buf = [0; N];
        m.render(&mut buf).unwrap();
        assert_eq!(&buf[..8], &[1100, -1100, -330, 330, 1100, -1100, -330, 330]);
        drop(m);
        std::fs::remove_file(a).unwrap();
        std::fs::remove_file(b).unwrap();
    }
    #[test]

    fn exact_periods_and_wrap() {
        let q = Ring::new();
        for i in 0..600u32 {
            let v = i | ((65535 - i) << 16);
            q.push(&[v; 256]);
            let mut l = [0.; 256];
            let mut r = l;
            q.drain(&mut l, &mut r);
            assert!(l.iter().all(|x| *x == i as f32 / 32768.));
            assert!(r.iter().all(|x| *x == -(i as f32 + 1.) / 32768.));
        }
        assert_eq!(q.short.load(Ordering::Relaxed), 0);
    }
    #[test]
    fn packaged_title_continuous() {
        let Some(path) = std::env::var_os("MIRROR_TEST_TITLE") else {
            return;
        };
        let mut p = Producer::new(vec![path.into()]).unwrap();
        let q = Ring::new();
        let mut peak = 0f32;
        let mut reference = Mixer::default();
        reference
            .playlist(vec![std::env::var_os("MIRROR_TEST_TITLE").unwrap().into()])
            .unwrap();
        let mut expected = [0; N];
        let mut pos = N;
        for _ in 0..3750 {
            p.fill(&q, 48000).unwrap();
            let mut l = [0.; 256];
            let mut r = l;
            q.drain(&mut l, &mut r);
            for (&x, y) in l.iter().zip(r) {
                if pos == N {
                    reference.render(&mut expected).unwrap();
                    pos = 0;
                }
                assert_eq!(x, expected[pos] as f32 / 32768.);
                assert_eq!(y, expected[pos + 1] as f32 / 32768.);
                pos += 2;
                peak = peak.max(x.abs());
            }
        }
        assert!(peak > 0.01);
        assert_eq!(q.short.load(Ordering::Relaxed), 0);
    }
}

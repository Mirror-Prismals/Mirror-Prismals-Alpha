use crate::{Engine, Sample, DEFAULTS};
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateError(pub String);
impl std::fmt::Display for StateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}
impl std::error::Error for StateError {}
struct Reader<'a> {
    s: &'a [u8],
    at: usize,
}
impl Reader<'_> {
    fn u32(&mut self) -> Result<u32, StateError> {
        let end = self
            .at
            .checked_add(4)
            .ok_or_else(|| StateError("overflow".into()))?;
        let x = self
            .s
            .get(self.at..end)
            .ok_or_else(|| StateError("truncated state".into()))?;
        self.at = end;
        Ok(u32::from_le_bytes(x.try_into().unwrap()))
    }
    fn text(&mut self) -> Result<String, StateError> {
        let n = self.u32()? as usize;
        if n > 32768 {
            return Err(StateError("path too long".into()));
        }
        let end = self.at + n;
        let x = self
            .s
            .get(self.at..end)
            .ok_or_else(|| StateError("truncated path".into()))?;
        self.at = end;
        String::from_utf8(x.to_vec()).map_err(|_| StateError("invalid UTF-8 path".into()))
    }
}
impl Engine {
    /// Compatible with the prototype's SDK1..SDK4 state payloads.
    pub fn save_state(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&0x53444b34u32.to_le_bytes());
        for p in self.parameters {
            out.extend_from_slice(&p.to_le_bytes());
        }
        fn text(out: &mut Vec<u8>, s: &str) {
            out.extend_from_slice(&(s.len() as u32).to_le_bytes());
            out.extend_from_slice(s.as_bytes());
        }
        for d in 0..2 {
            text(&mut out, self.file_path(d));
        }
        for d in 0..2 {
            out.extend_from_slice(&(self.is_deck_playing(d) as u32).to_le_bytes());
        }
        out.extend_from_slice(&(self.library.len() as u32).to_le_bytes());
        for p in &self.library {
            text(&mut out, p);
        }
        out
    }
    /// Parse atomically; decode and publish only after the entire payload is valid.
    /// The loader runs on the calling thread; do not call this from an audio callback.
    pub fn load_state_with(
        &mut self,
        bytes: &[u8],
        mut load: impl FnMut(&str) -> Result<Sample, String>,
    ) -> Result<(), StateError> {
        let mut r = Reader { s: bytes, at: 0 };
        let magic = r.u32()?;
        if !(0x53444b31..=0x53444b34).contains(&magic) {
            return Err(StateError("unsupported state".into()));
        }
        let mut p = DEFAULTS;
        for v in p.iter_mut().take(if magic >= 0x53444b34 { 8 } else { 6 }) {
            *v = f32::from_bits(r.u32()?);
            if !v.is_finite() || !(0.0..=1.0).contains(v) {
                return Err(StateError("invalid parameter".into()));
            }
        }
        let paths = [r.text()?, r.text()?];
        let mut playing = [false; 2];
        if magic >= 0x53444b32 {
            for v in &mut playing {
                *v = match r.u32()? {
                    0 => false,
                    1 => true,
                    _ => return Err(StateError("invalid play state".into())),
                };
            }
        }
        let mut library = Vec::new();
        if magic >= 0x53444b33 {
            let n = r.u32()?;
            if n > 10000 {
                return Err(StateError("too many tracks".into()));
            }
            for _ in 0..n {
                library.push(r.text()?);
            }
        }
        let mut samples: [Option<Sample>; 2] = [None, None];
        let mut replace = [false; 2];
        for d in 0..2 {
            replace[d] = paths[d].is_empty() || paths[d] != self.file_path(d);
            if replace[d] && !paths[d].is_empty() {
                samples[d] = Some(load(&paths[d]).map_err(StateError)?);
            }
        }
        self.parameters = p;
        for d in 0..2 {
            if replace[d] {
                self.publish(d, samples[d].take());
            }
            self.set_deck_playing(d, playing[d]);
            self.reset_deck(d);
        }
        self.set_track_list(library);
        Ok(())
    }
    pub fn load_state(&mut self, bytes: &[u8]) -> Result<(), StateError> {
        self.load_state_with(bytes, |p| Sample::load_audio(p))
    }
}

/// Portable original SDK1–SDK4 preset envelope; parsing does not load audio.
#[derive(Clone, Debug)]
pub struct SavedState {
    pub parameters: [f32; 8],
    pub paths: [String; 2],
    pub playing: [bool; 2],
    pub library: Vec<String>,
}
impl SavedState {
    pub fn decode(bytes: &[u8]) -> Result<Self, StateError> {
        let mut r = Reader { s: bytes, at: 0 };
        let magic = r.u32()?;
        if !(0x53444b31..=0x53444b34).contains(&magic) {
            return Err(StateError("unsupported state".into()));
        }
        let mut parameters = DEFAULTS;
        for v in parameters
            .iter_mut()
            .take(if magic >= 0x53444b34 { 8 } else { 6 })
        {
            *v = f32::from_bits(r.u32()?);
            if !v.is_finite() || !(0.0..=1.0).contains(v) {
                return Err(StateError("invalid parameter".into()));
            }
        }
        let paths = [r.text()?, r.text()?];
        let mut playing = [false; 2];
        if magic >= 0x53444b32 {
            for v in &mut playing {
                *v = match r.u32()? {
                    0 => false,
                    1 => true,
                    _ => return Err(StateError("invalid play state".into())),
                };
            }
        }
        let mut library = Vec::new();
        if magic >= 0x53444b33 {
            let n = r.u32()?;
            if n > 10000 {
                return Err(StateError("too many tracks".into()));
            }
            for _ in 0..n {
                library.push(r.text()?);
            }
        }
        Ok(Self {
            parameters,
            paths,
            playing,
            library,
        })
    }
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&0x53444b34u32.to_le_bytes());
        for p in self.parameters {
            out.extend_from_slice(&p.to_le_bytes());
        }
        fn text(out: &mut Vec<u8>, s: &str) {
            out.extend_from_slice(&(s.len() as u32).to_le_bytes());
            out.extend_from_slice(s.as_bytes());
        }
        for s in &self.paths {
            text(&mut out, s);
        }
        for p in self.playing {
            out.extend_from_slice(&(p as u32).to_le_bytes());
        }
        out.extend_from_slice(&(self.library.len() as u32).to_le_bytes());
        for s in &self.library {
            text(&mut out, s);
        }
        out
    }
}

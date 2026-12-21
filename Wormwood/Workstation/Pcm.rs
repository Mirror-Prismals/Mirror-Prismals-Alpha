//! Immutable PCM for source rendering, undo and project snapshots.
//! Capture runs on the application worker. It streams into an anonymous spool,
//! then publishes a read-only mapping without copying a whole take on stop.
//! The native device callback only exchanges bounded blocks with that worker.
use crate::platform_runtime::pcm_file::{self, Mapping, Writer};
use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{Error, SeqAccess, Visitor},
};
use std::{fmt, ops::Deref, sync::Arc};

const STAGE: usize = 16_384;
const IN_MEMORY: usize = 1_048_576;
pub(super) enum Storage {
    Memory(Vec<f32>),
    Disk(Mapping),
}
impl Deref for Storage {
    type Target = [f32];
    fn deref(&self) -> &[f32] {
        match self {
            Self::Memory(x) => x,
            Self::Disk(x) => x.values(),
        }
    }
}
#[derive(Clone)]
pub(super) struct Samples(Arc<Storage>);
impl Deref for Samples {
    type Target = Arc<Storage>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl From<Vec<f32>> for Samples {
    fn from(pcm: Vec<f32>) -> Self {
        Self(Arc::new(Storage::Memory(pcm)))
    }
}
impl PartialEq for Samples {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(self, other) || self[..] == other[..]
    }
}
impl fmt::Debug for Samples {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PCM").field("samples", &self.len()).finish()
    }
}
impl Samples {
    pub(super) fn resident_len(&self) -> usize {
        match self.0.as_ref() {
            Storage::Memory(x) => x.len(),
            Storage::Disk(_) => 0,
        }
    }
    pub(super) fn stream(
        values: impl IntoIterator<Item = Result<f32, String>>,
    ) -> Result<Self, String> {
        let mut decoded = Decoder::default();
        for value in values {
            decoded.push(value?)?;
        }
        decoded.finish()
    }
}

use base64::{Engine, engine::general_purpose::STANDARD};
// Keep small arrays readable and accept existing sessions of any size. A large
// recording is serialized a page at a time. Bit-exact little-endian f32 data
// remains self-contained when a session is moved to a different machine.
pub(super) const PACKED_VALUES: usize = 12_288; // 48 KiB, 64 KiB in Base64
const PCM_KEY: &str = "f32le_base64";
struct Pages<'a>(&'a [f32]);
impl Serialize for Pages<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::{Error, SerializeSeq};
        let mut seq = serializer.serialize_seq(Some(self.0.len().div_ceil(PACKED_VALUES)))?;
        let mut scratch = Vec::with_capacity(PACKED_VALUES * 4);
        let mut encoded = String::with_capacity(65536);
        for page in self.0.chunks(PACKED_VALUES) {
            scratch.clear();
            encoded.clear();
            for sample in page {
                if !sample.is_finite() {
                    return Err(S::Error::custom("Nonfinite audio sample"));
                }
                scratch.extend_from_slice(&sample.to_le_bytes());
            }
            STANDARD.encode_string(&scratch, &mut encoded);
            seq.serialize_element(&encoded)?;
        }
        seq.end()
    }
}
impl Serialize for Samples {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if self.len() < PACKED_VALUES {
            return self[..].serialize(s);
        }
        use serde::ser::SerializeMap;
        let mut packed = s.serialize_map(Some(1))?;
        packed.serialize_entry(PCM_KEY, &Pages(&self[..]))?;
        packed.end()
    }
}

struct Packed(Samples);
impl<'de> Deserialize<'de> for Packed {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct PageVisitor;
        impl<'de> Visitor<'de> for PageVisitor {
            type Value = Packed;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("Base64 audio pages")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Packed, A::Error> {
                let mut bytes = vec![0u8; PACKED_VALUES * 4];
                let mut decoder = Decoder::default();
                let mut ended = false;
                while let Some(text) = seq.next_element::<String>()? {
                    if ended || text.is_empty() || text.len() > 65536 {
                        return Err(A::Error::custom("Invalid audio page length"));
                    }
                    let n = STANDARD
                        .decode_slice(text.as_bytes(), &mut bytes)
                        .map_err(A::Error::custom)?;
                    if n % 4 != 0 {
                        return Err(A::Error::custom("Truncated audio sample"));
                    }
                    for raw in bytes[..n].chunks_exact(4) {
                        decoder
                            .push(f32::from_le_bytes(raw.try_into().unwrap()))
                            .map_err(A::Error::custom)?;
                    }
                    ended = n != bytes.len();
                }
                Ok(Packed(decoder.finish().map_err(A::Error::custom)?))
            }
        }
        d.deserialize_seq(PageVisitor)
    }
}
impl<'de> Deserialize<'de> for Samples {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct PcmVisitor;
        impl<'de> Visitor<'de> for PcmVisitor {
            type Value = Samples;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an array of PCM values")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Samples, A::Error> {
                if map.next_key::<String>()?.as_deref() != Some(PCM_KEY) {
                    return Err(A::Error::custom("Unsupported audio encoding"));
                }
                let packed = map.next_value::<Packed>()?;
                if map.next_key::<String>()?.is_some() {
                    return Err(A::Error::custom("Duplicate audio encoding"));
                }
                Ok(packed.0)
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Samples, A::Error> {
                let mut decoder = Decoder::default();
                while let Some(value) = seq.next_element::<f32>()? {
                    decoder.push(value).map_err(A::Error::custom)?;
                }
                decoder.finish().map_err(A::Error::custom)
            }
        }
        d.deserialize_any(PcmVisitor)
    }
}

#[derive(Default)]
pub(super) struct Decoder {
    staging: Vec<f32>,
    disk: Option<Spool>,
    written: usize,
}
impl Decoder {
    pub(super) fn push(&mut self, x: f32) -> Result<(), String> {
        if !x.is_finite() {
            return Err("Nonfinite audio sample".into());
        }
        self.staging.push(x);
        if self.disk.is_none() && self.staging.len() >= IN_MEMORY && pcm_file::AVAILABLE {
            self.disk = Some(Spool::new()?);
        }
        if self.disk.is_some() && self.staging.len() >= STAGE {
            self.flush()?;
        } else if self.staging.len() > super::drum_sample::MAX_TIMELINE_VALUES {
            return Err("In-memory source capacity reached".into());
        }
        Ok(())
    }
    fn flush(&mut self) -> Result<(), String> {
        if !self.staging.is_empty() {
            self.disk
                .as_mut()
                .unwrap()
                .append(self.written, &self.staging)?;
            self.written += self.staging.len();
            self.staging.clear();
        }
        Ok(())
    }
    pub(super) fn finish(mut self) -> Result<Samples, String> {
        if self.disk.is_none() {
            return Ok(self.staging.into());
        }
        self.flush()?;
        self.disk.as_mut().unwrap().finish(self.written)
    }
}

// A staged capture and its last accepted state share this writer. Always
// append at the accepted position so rejection on another lane is retryable.
pub(super) struct Spool(Backing, Option<super::recording_file::Originals>);
enum Backing {
    File(Writer),
    Memory(Vec<f32>),
    Sealed(Samples),
}
impl Spool {
    pub(super) fn new() -> Result<Self, String> {
        if pcm_file::AVAILABLE {
            Ok(Self(
                Backing::File(
                    Writer::new().map_err(|e| format!("Cannot create recording file: {e}"))?,
                ),
                None,
            ))
        } else {
            Ok(Self(Backing::Memory(Vec::new()), None))
        }
    }
    pub(super) fn recording(
        lane: &str,
        frame: u64,
        rate: u32,
        channels: usize,
    ) -> Result<Self, String> {
        if cfg!(test) {
            return Self::new();
        }
        let dir =
            super::audio_library::user_root(&super::cardinal_theme::root()).join("Recordings");
        Self::recording_in(&dir, lane, frame, rate, channels)
    }
    fn recording_in(
        dir: &std::path::Path,
        lane: &str,
        frame: u64,
        rate: u32,
        channels: usize,
    ) -> Result<Self, String> {
        let mut writer = Self::new()?;
        if pcm_file::AVAILABLE {
            writer.1 = Some(
                super::recording_file::Originals::new(&dir, lane, frame, rate, channels).map_err(
                    |e| format!("Cannot create a recovery WAV in {}: {e}", dir.display()),
                )?,
            );
        }
        Ok(writer)
    }
    pub(super) fn append(&mut self, at: usize, values: &[f32]) -> Result<(), String> {
        if let Some(original) = &mut self.1 {
            original
                .append(at, values)
                .map_err(|e| format!("Cannot write the original recording: {e}"))?;
        }
        match &mut self.0 {
            Backing::Memory(v) => {
                if at > v.len()
                    || at
                        .checked_add(values.len())
                        .is_none_or(|n| n > super::drum_sample::MAX_TIMELINE_VALUES)
                {
                    return Err("In-memory recording capacity reached".into());
                }
                v.truncate(at);
                v.extend_from_slice(values);
                Ok(())
            }
            Backing::File(file) => file
                .append(at, values)
                .map_err(|e| format!("Cannot write recording file: {e}")),
            Backing::Sealed(_) => Err("Recording is sealed".into()),
        }
    }
    pub(super) fn finish(&mut self, count: usize) -> Result<Samples, String> {
        if let Some(original) = &mut self.1 {
            original
                .finish(count)
                .map_err(|e| format!("Cannot finalize the original recording: {e}"))?;
            self.1 = None;
        }
        let result = match &mut self.0 {
            Backing::Memory(v) => {
                v.truncate(count);
                std::mem::take(v).into()
            }
            Backing::File(file) => Samples(Arc::new(Storage::Disk(
                file.seal(count)
                    .map_err(|e| format!("Cannot map recording file: {e}"))?,
            ))),
            Backing::Sealed(samples) => return Ok(samples.clone()),
        };
        self.0 = Backing::Sealed(result.clone());
        Ok(result)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retried_block_and_sealed_retries_preserve_exact_samples() {
        let mut spool = Spool::new().unwrap();
        spool.append(0, &[0.25, -0.25]).unwrap();
        spool.append(2, &[0.5, -0.5, 2., 3.]).unwrap();
        spool.append(2, &[1., -1.]).unwrap();
        let pcm = spool.finish(4).unwrap();
        assert_eq!(&pcm[..], &[0.25, -0.25, 1., -1.]);
        assert_eq!(pcm, spool.finish(4).unwrap());
        assert!(spool.append(0, &[0.]).is_err());
    }
    #[test]
    fn recording_reopens_after_drop_and_original_is_independent_of_playback() {
        if !pcm_file::AVAILABLE {
            return;
        }
        let dir =
            std::env::temp_dir().join(format!("mirror-spool-recovery-{}", std::process::id()));
        let mut spool = Spool::recording_in(&dir, "Guitar", 1200, 48000, 2).unwrap();
        let block = [0.1, -0.9, 0.5, -0.2].repeat(4096);
        spool.append(0, &block).unwrap();
        let path = std::fs::read_dir(&dir)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let recovered = super::super::drum_sample::read_timeline(&path).unwrap();
        assert_eq!(&recovered.samples[..], block.as_slice());
        spool.append(block.len(), &block).unwrap();
        let recorded = spool.finish(2 * block.len()).unwrap();
        drop(spool);
        assert_eq!(
            recorded,
            super::super::drum_sample::read_timeline(&path)
                .unwrap()
                .samples
        );
        std::fs::remove_file(path).unwrap();
        assert_eq!(&recorded[block.len()..], block.as_slice());
        std::fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn old_and_new_sessions_preserve_audio_bits() {
        let legacy: Samples = serde_json::from_str("[0.0,-0.25,0.75]").unwrap();
        assert_eq!(&legacy[..], &[0., -0.25, 0.75]);
        let raw: Samples = (0..PACKED_VALUES * 3 + 1)
            .map(|n| ((n as f32) * 0.101).sin())
            .collect::<Vec<_>>()
            .into();
        let encoded = serde_json::to_vec(&raw).unwrap();
        assert!(encoded.len() < serde_json::to_vec(&raw[..]).unwrap().len() * 6 / 10);
        let copy: Samples = serde_json::from_reader(encoded.as_slice()).unwrap();
        assert_eq!(raw, copy);
        for malformed in [
            r#"{"f32le_base64":["AAAA"]}"#,
            r#"{"f32le_base64":["AACAfw=="]}"#,
            r#"{"f32le_base64":["AAAAAA==","AAAAAA=="]}"#,
        ] {
            assert!(serde_json::from_str::<Samples>(malformed).is_err());
        }
    }
    #[test]
    fn embedded_pcm_round_trips_and_spills_on_native() {
        let samples: Samples = vec![0.5; IN_MEMORY + 7].into();
        let restored: Samples =
            serde_json::from_reader(serde_json::to_vec(&samples).unwrap().as_slice()).unwrap();
        assert_eq!(samples, restored);
        if pcm_file::AVAILABLE {
            assert_eq!(restored.resident_len(), 0);
        }
    }
}

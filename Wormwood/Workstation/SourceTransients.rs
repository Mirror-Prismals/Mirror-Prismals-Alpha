//! Production onset analysis in original source frames. Cardinal algorithm1
//! remains explicitly available as detect_legacy. Run once per immutable source revision on a control/worker thread.
//! This is not a tempo map and does not modify source audio or warp markers.
use std::f32::consts::PI;
pub(crate) const ALGORITHM_VERSION: u32 = 3;
const FFT_SIZE: usize = 1024;
const HOP: usize = 256;
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Transient {
    pub source_frame: u64,
    pub spectral_flux: f32,
    pub strength: f32,
    pub confidence: f32,
}
#[derive(Clone, Copy, Default)]
struct Complex {
    re: f32,
    im: f32,
}
impl Complex {
    fn mul(self, b: Self) -> Self {
        Self {
            re: self.re * b.re - self.im * b.im,
            im: self.re * b.im + self.im * b.re,
        }
    }
    fn abs(self) -> f32 {
        self.re.hypot(self.im)
    }
}
fn fft(values: &mut [Complex]) {
    let n = values.len();
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            values.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let angle = -2f32 * PI / len as f32;
        let root = Complex {
            re: angle.cos(),
            im: angle.sin(),
        };
        for start in (0..n).step_by(len) {
            let mut phase = Complex { re: 1., im: 0. };
            for j in 0..len / 2 {
                let even = values[start + j];
                let odd = values[start + j + len / 2].mul(phase);
                values[start + j] = Complex {
                    re: even.re + odd.re,
                    im: even.im + odd.im,
                };
                values[start + j + len / 2] = Complex {
                    re: even.re - odd.re,
                    im: even.im - odd.im,
                };
                phase = phase.mul(root);
            }
        }
        len *= 2;
    }
}
/// Production detector: independent channel energy, centered spectral analysis,
/// then sample-domain attack refinement. The version-1 detector is retained
/// below as an explicit reference, not the production selection.
pub(crate) fn detect(
    samples: &[f32],
    channels: usize,
    sample_rate: u32,
) -> Result<Vec<Transient>, String> {
    if !(1..=2).contains(&channels)
        || samples.len() % channels != 0
        || samples.len() > 16_777_216
        || !(8000..=192000).contains(&sample_rate)
        || samples.iter().any(|v| !v.is_finite())
    {
        return Err("transient analysis requires bounded finite mono/stereo PCM at8–192kHz".into());
    }
    let frames = samples.len() / channels;
    if frames < FFT_SIZE {
        return Ok(Vec::new());
    }
    let count = frames.div_ceil(HOP) + 1;
    let mut flux = vec![0f32; count];
    let mut energy = vec![0f32; count];
    let mut relative_flux = vec![0f32; count];
    let mut broadband_flux = vec![0f32; count];
    let mut previous = vec![0f32; FFT_SIZE / 2 + 1];
    let mut spectrum = vec![Complex::default(); FFT_SIZE];
    let mut right_spectrum = spectrum.clone();
    for frame in 0..count {
        let offset = frame as isize * HOP as isize - FFT_SIZE as isize / 2;
        let mut squares = 0f32;
        for i in 0..FFT_SIZE {
            let at = offset + i as isize;
            let left = if at >= 0 {samples.get(at as usize * channels).copied().unwrap_or(0.)} else {0.};
            let right = if channels > 1 && at >= 0 {samples.get(at as usize * channels + 1).copied().unwrap_or(0.)} else {left};
            let window = 0.5 - 0.5 * (2. * PI * i as f32 / (FFT_SIZE - 1) as f32).cos();
            spectrum[i] = Complex {re:left * window,im:0.};
            right_spectrum[i] = Complex {re:right * window,im:0.};
            squares += (left*left + right*right)*0.5;
        }
        fft(&mut spectrum);
        fft(&mut right_spectrum);
        let mut sum = 0f32;
        let mut total = 0f32;
        let mut high_flux = 0f32;
        for bin in 1..=FFT_SIZE / 2 {
            let magnitude = ((spectrum[bin].abs().powi(2) + right_spectrum[bin].abs().powi(2))*0.5).sqrt();
            total += magnitude;
            let delta = magnitude - previous[bin];
            if delta > 0. {
                let weight = 0.5f32 + bin as f32 / FFT_SIZE as f32;
                sum += delta * weight;
                if bin as f32 * sample_rate as f32 / FFT_SIZE as f32 > 200. {high_flux += delta * weight;}
            }
            previous[bin] = magnitude;
        }
        flux[frame] = sum;
        relative_flux[frame] = sum / total.max(1e-9);
        broadband_flux[frame] = high_flux / total.max(1e-9);
        energy[frame] = (squares / FFT_SIZE as f32).sqrt();
    }
    let radius = 8;
    let gap = ((0.045f64 * sample_rate as f64 / HOP as f64) as usize).max(1);
    let mut last = None;
    let mut marks: Vec<Transient> = Vec::new();
    for frame in 0..count.saturating_sub(1) {
        let begin = frame.saturating_sub(radius);
        let end = count.min(frame + radius + 1);
        let mut mean = 0f32;
        for v in &flux[begin..end] {
            mean += *v;
        }
        mean /= (end - begin).max(1) as f32;
        let mut variance = 0f32;
        for v in &flux[begin..end] {
            let d = *v - mean;
            variance += d * d;
        }
        let deviation = (variance / (end - begin).max(1) as f32).sqrt();
        let threshold = mean + deviation * 1.35f32;
        // A local maximum alone promotes floating-point/leakage ripple in steady
        // tones. Require a meaningful fraction of the spectrum to arrive.
        let peak = relative_flux[frame] > 0.06
            && frame * HOP < frames.saturating_sub(FFT_SIZE / 2)
            && flux[frame] > threshold
            && (frame == 0 || flux[frame] >= flux[frame - 1])
            && flux[frame] > flux[frame + 1]
            && energy[frame] > 1e-5f32;
        if !peak {
            continue;
        }
        let onset=refine_onset(samples,channels,frame*HOP);
        // A 50 ms energy comparison spans several low-frequency half-cycles.
        // It rejects periodic spectral leakage while retaining genuine attacks;
        // large upper-spectrum novelty also admits attacks without a level rise.
        let window=(sample_rate as usize/20).max(1);
        let power=|a:usize,b:usize|->f64{samples[a*channels..b*channels].iter().map(|v|(*v as f64).powi(2)).sum::<f64>()/(window*channels)as f64};
        let before=power(onset.saturating_sub(window),onset);
        let after=power(onset,(onset+window).min(frames));
        if after<=before*1.35 && broadband_flux[frame]<0.10 {continue;}
        if last.is_some_and(|prior| frame - prior < gap) {
            if marks.last().is_some_and(|m| flux[frame] > m.spectral_flux) {
                marks.pop();
            } else {
                continue;
            }
        }
        marks.push(Transient {
            source_frame: onset as u64,
            spectral_flux: flux[frame],
            strength: flux[frame] / threshold.max(1e-9),
            confidence: ((flux[frame] - threshold) / threshold.max(1e-9)).clamp(0., 1.),
        });
        last = Some(frame);
    }
    marks.sort_by_key(|m|m.source_frame);
    let mut result:Vec<Transient> = Vec::new();
    for mark in marks {
        if let Some(last)=result.last_mut().filter(|last|mark.source_frame.saturating_sub(last.source_frame)<(0.045*sample_rate as f64) as u64) {
            if mark.spectral_flux>last.spectral_flux {*last=mark;}
        } else {result.push(mark);}
    }
    Ok(result)
}
fn refine_onset(samples:&[f32],channels:usize,center:usize)->usize {
    let frames=samples.len()/channels;
    let energy=|i:usize|->f64{if i>=frames{0.}else{samples[i*channels..(i+1)*channels].iter().map(|v|(*v as f64).powi(2)).sum::<f64>()/channels as f64}};
    let start=center.saturating_sub(FFT_SIZE/2);
    let end=(center+FFT_SIZE/2).min(frames.saturating_sub(1));
    let width=32;
    let mut before=(start.saturating_sub(width)..start).map(&energy).sum::<f64>();
    let mut after=(start..start+width).map(&energy).sum::<f64>();
    let (mut best,mut position)=(f64::NEG_INFINITY,start);
    for i in start..=end {
        let rise=after-before;
        if rise>=best {best=rise;position=i;}
        before+=energy(i);if i>=width{before-=energy(i-width);}
        after+=energy(i+width)-energy(i);
    }
    position
}
/// Same1024/256 source analysis as Cardinal. Stereo is averaged before the FFT
/// (including original cancellation for opposite-phase channels). Output order
/// and source_frame addresses are preserved; they are NOT FFT-window centers.
#[allow(dead_code)]
pub(crate) fn detect_legacy(
    samples: &[f32],
    channels: usize,
    sample_rate: u32,
) -> Result<Vec<Transient>, String> {
    if !(1..=2).contains(&channels)
        || samples.len() % channels != 0
        || samples.len() > 16_777_216
        || !(8000..=192000).contains(&sample_rate)
        || samples.iter().any(|v| !v.is_finite())
    {
        return Err("transient analysis requires bounded finite mono/stereo PCM at8–192kHz".into());
    }
    let frames = samples.len() / channels;
    if frames < FFT_SIZE {
        return Ok(Vec::new());
    }
    let count = 1 + (frames - FFT_SIZE) / HOP;
    let mut flux = vec![0f32; count];
    let mut energy = vec![0f32; count];
    let mut previous = vec![0f32; FFT_SIZE / 2 + 1];
    let mut spectrum = vec![Complex::default(); FFT_SIZE];
    for frame in 0..count {
        let offset = frame * HOP;
        let mut squares = 0f32;
        for i in 0..FFT_SIZE {
            let at = (offset + i) * channels;
            let left = samples[at];
            let right = if channels > 1 { samples[at + 1] } else { left };
            let mono = 0.5f32 * (left + right);
            let window = 0.5f32 - 0.5f32 * (2f32 * PI * i as f32 / (FFT_SIZE - 1) as f32).cos();
            spectrum[i] = Complex {
                re: mono * window,
                im: 0.,
            };
            squares += mono * mono;
        }
        fft(&mut spectrum);
        let mut sum = 0f32;
        for bin in 1..=FFT_SIZE / 2 {
            let magnitude = spectrum[bin].abs();
            let delta = magnitude - previous[bin];
            if delta > 0. {
                let weight = 0.5f32 + bin as f32 / FFT_SIZE as f32;
                sum += delta * weight;
            }
            previous[bin] = magnitude;
        }
        flux[frame] = sum;
        energy[frame] = (squares / FFT_SIZE as f32).sqrt();
    }
    let radius = 8;
    let gap = ((0.045f64 * sample_rate as f64 / HOP as f64) as usize).max(1);
    let mut last = None;
    let mut marks: Vec<Transient> = Vec::new();
    for frame in 1..count.saturating_sub(1) {
        let begin = frame.saturating_sub(radius);
        let end = count.min(frame + radius + 1);
        let mut mean = 0f32;
        for v in &flux[begin..end] {
            mean += *v;
        }
        mean /= (end - begin).max(1) as f32;
        let mut variance = 0f32;
        for v in &flux[begin..end] {
            let d = *v - mean;
            variance += d * d;
        }
        let deviation = (variance / (end - begin).max(1) as f32).sqrt();
        let threshold = mean + deviation * 1.35f32;
        let peak = flux[frame] > threshold
            && flux[frame] >= flux[frame - 1]
            && flux[frame] > flux[frame + 1]
            && energy[frame] > 1e-5f32;
        if !peak {
            continue;
        }
        if last.is_some_and(|prior| frame - prior < gap) {
            if marks.last().is_some_and(|m| flux[frame] > m.spectral_flux) {
                marks.pop();
            } else {
                continue;
            }
        }
        marks.push(Transient {
            source_frame: (frame * HOP) as u64,
            spectral_flux: flux[frame],
            strength: flux[frame] / threshold.max(1e-9),
            confidence: ((flux[frame] - threshold) / threshold.max(1e-9)).clamp(0., 1.),
        });
        last = Some(frame);
    }
    Ok(marks)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn attacks() -> Vec<f32> {
        let mut x = vec![0.; 65536];
        let mut state = 17u32;
        for start in [4000, 16000, 17024, 32000, 48000] {
            for i in 0..256 {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                x[start + i] =
                    (state as i32 as f32 / 2147483648f32) * if start == 17024 { 1. } else { 0.4 };
            }
        }
        x
    }
    #[test]
    fn silence_short_and_low_energy_have_no_marks() {
        assert!(detect(&[], 1, 48000).unwrap().is_empty());
        assert!(detect(&vec![1.; 1023], 1, 48000).unwrap().is_empty());
        assert!(detect(&vec![0.; 32768], 1, 48000).unwrap().is_empty());
        let quiet: Vec<f32> = attacks().into_iter().map(|x| x * 1e-7).collect();
        assert!(detect(&quiet, 1, 48000).unwrap().is_empty());
    }
    #[test]
    fn legacy_source_marks_keep_hop_clock_and_original_minimum_gap() {
        let marks = detect_legacy(&attacks(), 1, 48000).unwrap();
        assert!(marks.len() >= 4);
        assert!(marks.iter().all(|m| m.source_frame % 256 == 0
            && m.strength > 1.
            && m.confidence >= 0.
            && m.confidence <= 1.));
        let gap = (0.045f64 * 48000. / 256.) as u64 * 256;
        assert!(
            marks
                .windows(2)
                .all(|m| m[1].source_frame - m[0].source_frame >= gap)
        );
    }
    #[test]
    fn legacy_stereo_average_has_original_phase_cancellation() {
        let mono = attacks();
        let same: Vec<f32> = mono.iter().flat_map(|x| [*x, *x]).collect();
        let opposite: Vec<f32> = mono.iter().flat_map(|x| [*x, -*x]).collect();
        assert_eq!(
            detect_legacy(&mono, 1, 48000).unwrap(),
            detect_legacy(&same, 2, 48000).unwrap()
        );
        assert!(detect_legacy(&opposite, 2, 48000).unwrap().is_empty());
    }
    #[test]
    fn malformed_or_nonfinite_input_is_rejected() {
        assert!(detect(&[0., 1., 2.], 2, 48000).is_err());
        assert!(detect(&[f32::NAN; 1024], 1, 48000).is_err());
        assert!(detect(&[0.; 1024], 1, 0).is_err());
    }
}

// Keep one immutable source analysis; unrelated document/clip edits do not
// re-run FFT analysis, and this cache cannot accumulate source allocations.
#[derive(Default)]pub(super) struct Cache{entry:Option<(super::playback::Source,std::sync::Arc<Vec<Transient>>)>}
impl Cache{pub(super) fn marks(&mut self,source:&super::playback::Source)->Result<std::sync::Arc<Vec<Transient>>,String>{
 if let Some((old,marks))=&self.entry{if old.sample_rate==source.sample_rate&&old.channels==source.channels&&std::sync::Arc::ptr_eq(&old.samples,&source.samples){return Ok(marks.clone());}}
 let marks=std::sync::Arc::new(detect(&source.samples,source.channels,source.sample_rate)?);self.entry=Some((source.clone(),marks.clone()));Ok(marks)
}}
#[cfg(test)]mod cache_tests{use super::*;#[test]fn immutable_source_identity_controls_analysis_reuse(){let mut c=Cache::default();let a=super::super::playback::Source{sample_rate:8000,channels:1,samples:vec![0.;2048].into()};let x=c.marks(&a).unwrap();let y=c.marks(&a).unwrap();assert!(std::sync::Arc::ptr_eq(&x,&y));let b=super::super::playback::Source{samples:vec![0.;2048].into(),..a};assert!(!std::sync::Arc::ptr_eq(&x,&c.marks(&b).unwrap()));}}

#[cfg(test)] mod onset_v2_tests {
 use super::*;
 fn impulses()->Vec<f32>{let mut x=vec![0.;48000];for i in [0,6007,12019,24031,42011]{x[i]=0.8;}x}
 #[test] fn warp_onsets_resolve_attack_samples_including_clip_start(){
  let marks=detect(&impulses(),1,48000).unwrap();
  for expected in [0,6007,12019,24031,42011]{assert!(marks.iter().any(|m|m.source_frame.abs_diff(expected)<=1),"missing {expected}: {marks:?}");}
 }
 #[test] fn warp_onsets_preserve_antiphase_and_single_channel_attacks(){
  let x=impulses();let mono=detect(&x,1,48000).unwrap();
  for stereo in [x.iter().flat_map(|v|[*v,-*v]).collect::<Vec<_>>(),x.iter().flat_map(|v|[*v,0.]).collect()]{
   let marks=detect(&stereo,2,48000).unwrap();assert_eq!(mono.iter().map(|m|m.source_frame).collect::<Vec<_>>(),marks.iter().map(|m|m.source_frame).collect::<Vec<_>>());
  }
 }
}

#[cfg(test)] mod onset_v3_tests {
 use super::*;
 #[test] fn sustained_tones_do_not_fill_the_warp_map() {
  for rate in [8000,44100,48000,96000] {for hz in [30.,55.,110.,440.,997.,4000.] {
   if hz>=rate as f64*0.5 {continue;}
   let pcm:Vec<f32>=(0..rate*2).map(|i|(0.7*(i as f64*hz*std::f64::consts::TAU/rate as f64).sin())as f32).collect();
   let marks=detect(&pcm,1,rate).unwrap();
   assert!(marks.iter().all(|m|m.source_frame<1024),"{rate} {hz}: {marks:?}");
  }}
 }
 #[test] fn separated_tone_attacks_remain_detectable() {
  let mut pcm=vec![0.;48000];for start in [5000,17000,31000] {for i in 0..4000 {pcm[start+i]=(0.6*(i as f64*440.*std::f64::consts::TAU/48000.).sin())as f32;}}
  let marks=detect(&pcm,1,48000).unwrap();for start in [5000,17000,31000] {assert!(marks.iter().any(|m|m.source_frame.abs_diff(start)<128),"{marks:?}");}
 }
}

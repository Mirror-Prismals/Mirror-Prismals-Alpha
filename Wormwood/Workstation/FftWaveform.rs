//! Source-aligned detailed FFT colors and signed stereo extrema.
//! Analysis runs on the document/control side, never in an audio callback.
use super::{playback::Source, source_analysis::{fft, Complex}};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::OnceLock};
const BLOCK: usize = 256;
const PALETTE: [[f32;3];5] = [
    [0.188235,0.164706,0.145098], [1.,0.2,0.3], [1.,0.6,0.2], [1.,1.,0.2], [0.2,1.,0.2],
];
fn color(frequency:f32)->[f32;3] {
    if frequency<=0. {return PALETTE[0];}
    let position=((frequency.clamp(20.,1200.).log10()-20f32.log10())/(1200f32.log10()-20f32.log10()))*3.;
    let segment=(position.floor()as usize).min(2);let t=(position-segment as f32).clamp(0.,1.);let t=t*t*(3.-2.*t);
    std::array::from_fn(|i|PALETTE[segment+1][i]*(1.-t)+PALETTE[segment+2][i]*t)
}
// Detailed Cardinal trial: keep the warm family while distinguishing upper
// mids/highs that the original palette collapsed to the same green.
fn detailed_color(hz:f32)->[f32;3] {
    if hz<=0. {return PALETTE[0];}
    const STOPS:[(f32,[f32;3]);8]=[
        (40.,[1.,0.2,0.3]), (160.,[1.,0.48,0.12]),
        (400.,[1.,0.78,0.08]), (800.,[1.,1.,0.12]),
        (1600.,[0.67,1.,0.08]), (3200.,[0.24,0.94,0.15]),
        (6400.,[0.06,0.78,0.37]), (16000.,[0.04,0.62,0.52]),
    ];
    let hz=hz.clamp(STOPS[0].0,STOPS[7].0);
    for pair in STOPS.windows(2) {
        let [(lo,a),(hi,b)]=pair else {unreachable!()};
        if hz<=*hi {
            let t=(hz/lo).ln()/(hi/lo).ln();
            return std::array::from_fn(|c|a[c]+(b[c]-a[c])*t);
        }
    }
    STOPS[7].1
}
fn detailed_frequency(source:&Source,block:usize)->f32 {
    // Center the Hann window on the original source-aligned 256-frame block.
    tracked_frequency(source,block*2+1)
}
/// A-weighting power response (the 1 kHz normalization cancels in the CDF).
/// Formula reference: Altair OptiStruct DRESP1 frequency weighting equations.
fn a_power(f:f64)->f64 {
    let f2=f*f;
    let r=12200f64.powi(2)*f2*f2 / ((f2+20.6f64.powi(2))*(f2+12200f64.powi(2))*((f2+107.7f64.powi(2))*(f2+737.9f64.powi(2))).sqrt());
    r*r
}
/// Redistribute hue over log frequency by integrated A-weighting power.
/// This is a display coordinate, not a loudness reading or an audio filter.
pub(super) fn rainbow_position(frequency:f32)->f32 {
    const N:usize=2048;
    static CDF:OnceLock<Vec<f64>>=OnceLock::new();
    let table=CDF.get_or_init(||{
        let mut cdf=vec![0.;N+1];let mut previous=a_power(20.);
        for i in 1..=N{let current=a_power(20.*1000f64.powf(i as f64/N as f64));cdf[i]=cdf[i-1]+(previous+current)*0.5;previous=current;}
        let total=cdf[N];for value in &mut cdf{*value/=total;}cdf
    });
    if !frequency.is_finite()||frequency<=20. {return 0.;}
    let x=((frequency.min(20000.)as f64/20.).ln()/1000f64.ln()*N as f64).clamp(0.,N as f64);
    let i=(x.floor()as usize).min(N-1);(table[i]+(table[i+1]-table[i])*(x-i as f64))as f32
}
pub(super) fn rainbow_at(position:f32)->[f32;3] {
    const COLORS:[[f32;3];7]=[[1.,0.,0.],[1.,0.5,0.],[1.,1.,0.],[0.,1.,0.],[0.,0.,1.],[75./255.,0.,130./255.],[148./255.,0.,211./255.]];
    let x=position.clamp(0.,1.)*6.;let i=(x.floor()as usize).min(5);let t=x-i as f32;
    std::array::from_fn(|c|COLORS[i][c]*(1.-t)+COLORS[i+1][c]*t)
}
pub(super) fn rainbow_color(frequency:f32)->[f32;3] {
    if frequency<=0. {PALETTE[0]}else{rainbow_at(rainbow_position(frequency))}
}
// Overlapping, Hann-windowed analysis for smoothly tracked rainbow hue.
// The Cardinal 256-frame analysis below remains available independently.
const COLOR_WINDOW:usize=1024;
const COLOR_HOP:usize=128;
fn tracked_frequency(source:&Source,hop:usize)->f32 {
    let frames=source.samples.len()/source.channels;let center=hop*COLOR_HOP;
    let mut bins=vec![Complex::default();COLOR_WINDOW];
    for (i,bin) in bins.iter_mut().enumerate(){
        let frame=center as i64+i as i64-COLOR_WINDOW as i64/2;
        if frame>=0&&(frame as usize)<frames{
            let sample=source.stereo(frame as usize);
            let window=0.5-0.5*(std::f64::consts::TAU*i as f64/(COLOR_WINDOW-1)as f64).cos();
            bin.re=(sample[0]as f64+sample[1]as f64)*0.5*window;
        }
    }
    fft(&mut bins);
    let power=|i:usize| bins[i].re*bins[i].re+bins[i].im*bins[i].im;
    let peak=(1..COLOR_WINDOW/2).max_by(|a,b|power(*a).total_cmp(&power(*b))).unwrap();
    if power(peak)<1e-8{return 0.;}
    let (a,b,c)=(power(peak-1).max(1e-20).ln(),power(peak).max(1e-20).ln(),power(peak+1).max(1e-20).ln());
    let denominator=a-2.*b+c;
    let offset=if denominator.abs()>1e-12{(0.5*(a-c)/denominator).clamp(-0.5,0.5)}else{0.};
    ((peak as f64+offset)*source.sample_rate as f64/COLOR_WINDOW as f64)as f32
}
fn smooth_frequency(source:&Source,frame:f64,cache:&mut BTreeMap<usize,f32>)->f32 {
    let x=frame/COLOR_HOP as f64;let i=x.floor()as usize;
    let a=*cache.entry(i).or_insert_with(||tracked_frequency(source,i));
    let b=*cache.entry(i+1).or_insert_with(||tracked_frequency(source,i+1));
    if a<=0.{return b;}if b<=0.{return a;}
    (a.ln()+(b.ln()-a.ln())*(x-i as f64)as f32).exp()
}
fn frequency(source:&Source,block:usize)->f32 {
    let frames=source.samples.len()/source.channels;
    if frames==0{return 0.;}
    let mut values=[Complex::default();BLOCK];
    for (i,value) in values.iter_mut().enumerate(){
        let sample=source.stereo((block*BLOCK+i).min(frames-1));
        value.re=(sample[0]as f64+sample[1]as f64)*0.5;
    }
    fft(&mut values);
    let mut peak=1e-6;let mut bin=0;
    for (i,value) in values.iter().enumerate().take(BLOCK/2).skip(1){
        let power=value.re*value.re+value.im*value.im;
        if power>peak{peak=power;bin=i;}
    }
    source.sample_rate as f32*bin as f32/BLOCK as f32
}
/// Rows are [minL,maxL,minR,maxR,red,green,blue,dominant_hz]. Each output
/// column keeps the strongest source block's color. A ninth value carries
/// the overlapping-window frequency used for smoothly tracked rainbow hue.
pub(super) fn analyze(source:&Source,first:usize,last:usize,columns:usize)->Value {
    let columns=columns.clamp(1,2048);let frames=source.samples.len()/source.channels;
    let first=first.min(frames);let last=last.min(frames).max(first);let count=last-first;
    let mut colors=BTreeMap::new();let mut smooth=BTreeMap::new();let mut rows=Vec::with_capacity(columns);
    for x in 0..columns {
        let begin=first+x*count/columns;let end=(first+(x+1)*count/columns).max(begin+1).min(last);
        let mut range=[1f32,-1.,1.,-1.];let mut strongest=begin;let mut peak=-1f32;
        for frame in begin..end {
            let sample=source.stereo(frame);
            for c in 0..2{range[c*2]=range[c*2].min(sample[c].clamp(-1.,1.));range[c*2+1]=range[c*2+1].max(sample[c].clamp(-1.,1.));}
            let p=sample[0].abs().max(sample[1].abs());if p>peak{peak=p;strongest=frame;}
        }
        if begin>=end{range=[0.;4];}
        let hz=if peak>0. {*colors.entry(strongest/BLOCK).or_insert_with(||frequency(source,strongest/BLOCK))}else{0.};
        let tracked=if peak>0.{smooth_frequency(source,(begin+end)as f64*0.5,&mut smooth)}else{0.};
        let rgb=color(hz);rows.push([range[0],range[1],range[2],range[3],rgb[0],rgb[1],rgb[2],hz,tracked]);
    }
    json!(rows)
}
// Energy-weighted Cardinal colors over source-aligned FFT blocks. Prefix sums
// make each visible-column query constant-time after the first source analysis.
// The legacy palette/estimator remain available for explicit A/B comparison.
struct CardinalSummary {prefix:Vec<[f64;5]>,frames:usize}
impl CardinalSummary {
 fn new(source:&Source)->Self{
  Self::with_style(source,std::env::var("WORMWOOD_STAINED_GLASS_PREVIEW").as_deref()==Ok("1") || std::env::var("WORMWOOD_WAVEFORM_LEGACY_COLOR").as_deref()==Ok("1"))
 }
 fn with_style(source:&Source,legacy:bool)->Self{
  let frames=source.samples.len()/source.channels;let mut prefix=vec![[0.;5]];
  for start in (0..frames).step_by(BLOCK){
   let hz=if legacy{frequency(source,start/BLOCK)}else{detailed_frequency(source,start/BLOCK)};let rgb=if legacy{color(hz)}else{detailed_color(hz)};let mut energy=0.;
   for frame in start..(start+BLOCK).min(frames){let a=source.stereo(frame);energy+=(a[0]as f64*a[0]as f64+a[1]as f64*a[1]as f64)*0.5;}
   let mut sum=*prefix.last().unwrap();for c in 0..3{sum[c]+=rgb[c]as f64*energy;}sum[3]+=hz as f64*energy;sum[4]+=energy;prefix.push(sum);
  }Self{prefix,frames}
 }
 fn integral(&self,frame:usize)->[f64;5]{
  let frame=frame.min(self.frames);let block=frame/BLOCK;
  if block+1>=self.prefix.len(){return *self.prefix.last().unwrap();}
  let fraction=(frame%BLOCK)as f64/(self.frames-block*BLOCK).min(BLOCK)as f64;
  std::array::from_fn(|i|self.prefix[block][i]+(self.prefix[block+1][i]-self.prefix[block][i])*fraction)
 }
 fn column(&self,first:usize,last:usize)->[f32;4]{
  let a=self.integral(first);let b=self.integral(last);let energy=b[4]-a[4];
  if energy<=1e-15{return [PALETTE[0][0],PALETTE[0][1],PALETTE[0][2],0.];}
  std::array::from_fn(|i|((b[i]-a[i])/energy)as f32)
 }
}
fn cardinal_summary(source:&Source)->std::sync::Arc<CardinalSummary>{
 use std::sync::{Arc,Weak,Mutex};
 struct Entry{source:Weak<crate::workstation::pcm::Storage>,channels:usize,rate:u32,value:Arc<CardinalSummary>}
 static CACHE:OnceLock<Mutex<Vec<Entry>>>=OnceLock::new();
 let mut cache=CACHE.get_or_init(||Mutex::new(Vec::new())).lock().unwrap();cache.retain(|e|e.source.strong_count()>0);
 if let Some(e)=cache.iter().find(|e|e.channels==source.channels&&e.rate==source.sample_rate&&e.source.upgrade().is_some_and(|a|Arc::ptr_eq(&a,&source.samples))){return e.value.clone();}
 drop(cache);
 let value=Arc::new(CardinalSummary::new(source));
 let mut cache=CACHE.get().unwrap().lock().unwrap();
 if let Some(e)=cache.iter().find(|e|e.channels==source.channels&&e.rate==source.sample_rate&&e.source.upgrade().is_some_and(|a|Arc::ptr_eq(&a,&source.samples))){return e.value.clone();}
 cache.push(Entry{source:Arc::downgrade(&source.samples),channels:source.channels,rate:source.sample_rate,value:value.clone()});value
}
// One low-priority worker and one queued job bound background CPU/memory use.
// Requests own immutable PCM only, never Host/document/plugin/audio state.
// The UI polls readiness; it never waits for cold source analysis.
pub(super) fn prepare_async(source:&Source)->Result<bool,String>{
 use std::sync::{Arc,Weak,Mutex,atomic::{AtomicBool,Ordering},mpsc::{sync_channel,SyncSender,TrySendError}};
 struct Job{source:Source,ready:Arc<AtomicBool>}
 struct Entry{source:Weak<crate::workstation::pcm::Storage>,channels:usize,rate:u32,ready:Arc<AtomicBool>}
 struct Worker{sender:SyncSender<Job>,entries:Mutex<Vec<Entry>>}
 static WORKER:OnceLock<Result<Worker,String>>=OnceLock::new();
 let worker=WORKER.get_or_init(||{
  let (sender,receiver)=sync_channel::<Job>(1);
  std::thread::Builder::new().name("waveform-analysis".into()).spawn(move||{
   #[cfg(any(target_os="macos",target_os="ios"))]
   unsafe{
    unsafe extern "C"{fn pthread_set_qos_class_self_np(class:u32,relative:i32)->i32;}
    // QOS_CLASS_UTILITY: below user-initiated and audio preparation work.
    let _=pthread_set_qos_class_self_np(0x11,0);
   }
   while let Ok(job)=receiver.recv(){
    super::amplitude_rgb::prepare(&job.source);
    let _=cardinal_summary(&job.source);
    job.ready.store(true,Ordering::Release);
   }
  }).map_err(|e|format!("waveform analysis worker: {e}"))?;
  Ok(Worker{sender,entries:Mutex::new(Vec::new())})
 }).as_ref().map_err(Clone::clone)?;
 let mut entries=worker.entries.lock().map_err(|_|"waveform readiness lock poisoned")?;
 entries.retain(|e|e.source.strong_count()>0);
 if let Some(e)=entries.iter().find(|e|e.channels==source.channels&&e.rate==source.sample_rate&&e.source.upgrade().is_some_and(|a|Arc::ptr_eq(&a,&source.samples))){return Ok(e.ready.load(Ordering::Acquire));}
 let ready=Arc::new(AtomicBool::new(false));
 match worker.sender.try_send(Job{source:source.clone(),ready:ready.clone()}){
  Ok(())=>{entries.push(Entry{source:Arc::downgrade(&source.samples),channels:source.channels,rate:source.sample_rate,ready});Ok(false)},
  Err(TrySendError::Full(_))=>Ok(false),
  Err(TrySendError::Disconnected(_))=>Err("waveform analysis worker stopped".into()),
 }
}
/// Detailed Cardinal FFT palette with broad, energy-weighted colors at wide
/// zoom. Sub-block views keep the source block's color, independent of volume.
/// The returned mono and signed stereo extrema come from cached exact ranges.
pub(super) fn analyze_cardinal(source:&Source,first:usize,last:usize,columns:usize)->(Value,Vec<[f32;2]>) {
 let frames=source.samples.len()/source.channels;let first=first.min(frames);let last=last.min(frames).max(first);let count=last-first;let columns=columns.clamp(1,2048);
 let (mut rows,mono)=super::amplitude_rgb::analyze_preview(source,first,last,columns);let summary=cardinal_summary(source);
 for (x,row) in rows.as_array_mut().unwrap().iter_mut().enumerate(){
  let begin=first+x*count/columns;let end=(first+(x+1)*count/columns).max(begin+1).min(last);let color=summary.column(begin,end);
  for c in 0..4{row[4+c]=json!(color[c]);}
 }
 (rows,mono)
}
#[cfg(test)] mod tests {
 use super::*;
 fn tone()->Source{let samples=(0..4096).flat_map(|i|{let hz=if i<2048{375.}else{1125.};let a=if i<2048{0.2}else{0.8};let s=(std::f32::consts::TAU*hz*i as f32/48000.).sin()*a;[s,s*0.5]}).collect::<Vec<_>>();Source{sample_rate:48000,channels:2,samples:samples.into()}}
 #[test] fn detailed_estimate_distinguishes_nearby_tones_and_upper_greens(){
  let make=|hz:f32|Source{sample_rate:48000,channels:1,samples:(0..8192).map(|i|(std::f32::consts::TAU*hz*i as f32/48000.).sin()).collect::<Vec<_>>().into()};
  let a=make(440.);let b=make(470.);
  let fa=detailed_frequency(&a,16);let fb=detailed_frequency(&b,16);
  assert!((fa-440.).abs()<3. && (fb-470.).abs()<3.);
  assert_ne!(detailed_color(fa),detailed_color(fb));
  assert_ne!(detailed_color(1600.),detailed_color(3200.));
  assert_ne!(detailed_color(3200.),detailed_color(6400.));
 }
 #[test] fn cardinal_broad_colors_average_spectral_energy_and_keep_peaks(){
  let s=tone();let summary=CardinalSummary::with_style(&s,true);let result=summary.column(0,4096);let low=color(375.);let high=color(1125.);
  for c in 0..3{let expected=(low[c]+16.*high[c])/17.;assert!((result[c]-expected).abs()<1e-4);}
  let (rows,_)=analyze_cardinal(&s,0,4096,1);
  assert!(rows[0][0].as_f64().unwrap()< -0.79);assert!(rows[0][1].as_f64().unwrap()>0.79);
  let cache=cardinal_summary(&s);assert!(std::sync::Arc::ptr_eq(&cache,&cardinal_summary(&s)));
 }
 #[test] fn cardinal_broad_close_colors_remain_source_aligned(){
  let s=tone();let (whole,_)=analyze_cardinal(&s,0,4096,16);let (close,_)=analyze_cardinal(&s,277,287,32);
  for row in close.as_array().unwrap(){for c in 4..8{assert!((row[c].as_f64().unwrap()-whole[1][c].as_f64().unwrap()).abs()<0.001);}}
 }
 #[test] fn fft_color_tracks_frequency_and_extrema_track_stereo_amplitude(){
  let source=tone();let v=analyze(&source,0,4096,16);
  assert_eq!(v[1][7],375.);assert_eq!(v[12][7],1125.);assert_ne!(v[1][4],v[12][4]);
  assert!(v[1][0].as_f64().unwrap()< -0.19);assert!(v[1][1].as_f64().unwrap()>0.19);
  assert!(v[12][0].as_f64().unwrap()< -0.79);assert!(v[12][3].as_f64().unwrap()<0.41);
 }
 #[test] fn source_aligned_fft_color_is_stable_when_zoomed_or_trimmed(){
  let s=tone();let whole=analyze(&s,0,4096,16);let zoom=analyze(&s,256,512,512);
  for row in zoom.as_array().unwrap(){assert_eq!(row[7],whole[1][7]);assert_eq!(&row.as_array().unwrap()[4..7],&whole[1].as_array().unwrap()[4..7]);}
 }
 #[test] fn overview_uses_the_loudest_source_blocks_color(){let s=tone();let v=analyze(&s,0,4096,1);assert_eq!(v[0][7],1125.);}
 #[test] fn silence_and_subsample_views_are_finite_and_keep_signed_samples(){
  let mut s=tone();s.samples=vec![0.;512].into();let v=analyze(&s,0,256,512);assert!(v.as_array().unwrap().iter().all(|r|r[0]==0.&&r[1]==0.&&r[7]==0.));
  let s=tone();let v=analyze(&s,17,18,512);assert!(v.as_array().unwrap().iter().all(|r|r[0]==r[1]&&r[2]==r[3]));
 }
 #[test] fn rainbow_recolors_frequency_without_changing_fft_or_amplitude(){
  assert_ne!(rainbow_color(375.),color(375.));
  assert_eq!(rainbow_color(0.),PALETTE[0]);
  assert_ne!(rainbow_color(187.5),rainbow_color(750.));
  for frequency in [20.,80.,187.5,375.,750.,1200.,12000.] {assert!(rainbow_color(frequency).iter().all(|v|v.is_finite()&&(0. ..=1.).contains(v)));}
 }

 #[test] fn a_weighted_coordinate_spends_most_hues_on_the_audible_midrange(){
  assert_eq!(rainbow_position(20.),0.);assert_eq!(rainbow_position(20000.),1.);
  assert!(rainbow_position(500.)-rainbow_position(20.)<0.15);
  assert!(rainbow_position(8000.)-rainbow_position(500.)>0.7);
  let mut previous=0.;for i in 0..=1000{let p=rainbow_position(20.*1000f32.powf(i as f32/1000.));assert!(p>=previous);previous=p;}
 }
 #[test] fn roygbiv_has_true_anchors_and_continuous_transitions(){
  assert_eq!(rainbow_at(0.),[1.,0.,0.]);assert_eq!(rainbow_at(0.5),[0.,1.,0.]);
  assert_eq!(rainbow_at(1.),[148./255.,0.,211./255.]);
  for i in 1..6{let p=i as f32/6.;let a=rainbow_at(p-1e-5);let b=rainbow_at(p+1e-5);assert!(a.iter().zip(b).all(|(a,b)|(a-b).abs()<0.001));}
 }
 #[test] fn overlapping_analysis_tracks_between_old_fft_bins(){
  let s=Source{sample_rate:48000,channels:1,samples:(0..8192).map(|i|(std::f32::consts::TAU*440.*i as f32/48000.).sin()).collect::<Vec<_>>().into()};
  let v=analyze(&s,2048,4096,128);
  for row in v.as_array().unwrap(){assert!((row[8].as_f64().unwrap()-440.).abs()<3.);}
 }

 #[test] fn overlapping_color_is_source_aligned_across_zoom(){
  let s=Source{sample_rate:48000,channels:1,samples:(0..8192).map(|i|{let t=i as f32/48000.;(std::f32::consts::TAU*(200.*t+5000.*t*t)).sin()}).collect::<Vec<_>>().into()};
  let whole=analyze(&s,0,8192,64);let zoom=analyze(&s,1024,2048,8);
  for i in 0..8{assert_eq!(whole[8+i][8],zoom[i][8]);}
  assert!(zoom[7][8].as_f64().unwrap()>zoom[0][8].as_f64().unwrap());
 }

}

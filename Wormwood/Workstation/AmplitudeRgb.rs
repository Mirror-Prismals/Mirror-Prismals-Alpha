//! Literal signed 24-bit PCM bits displayed as RGB bytes. No spectral mapping.
use super::playback::Source;
use serde_json::{Value,json};

pub(super) fn bits(sample:f32)->u32 {
    if !sample.is_finite(){return 0;}
    let signed=(sample.clamp(-1.,1.)as f64*8_388_608.).round().clamp(-8_388_608.,8_388_607.)as i32;
    signed as u32 & 0x00ff_ffff
}
// Immutable-source summaries live only on the control side. Weak ownership avoids
// retaining decoded audio; pointer identity is checked by upgrading the Weak.
use std::sync::{Arc,Weak,Mutex,OnceLock};
const BLOCK:usize=64;
#[derive(Clone,Copy)]
struct Summary {mono:[f32;2],limits:[f32;4],peak:[f32;2],rgb:[f64;6],count:usize}
impl Summary {
 fn empty()->Self{Self{mono:[1.,-1.],limits:[1.,-1.,1.,-1.],peak:[0.;2],rgb:[0.;6],count:0}}
 fn add(&mut self,sample:[f32;2]){
  let mono=((sample[0]+sample[1])*0.5).clamp(-1.,1.);self.mono[0]=self.mono[0].min(mono);self.mono[1]=self.mono[1].max(mono);
  for c in 0..2 {let v=sample[c].clamp(-1.,1.);self.limits[c*2]=self.limits[c*2].min(v);self.limits[c*2+1]=self.limits[c*2+1].max(v);
   if self.count==0||v.abs()>self.peak[c].abs(){self.peak[c]=v;}
   let code=bits(v);for k in 0..3{self.rgb[c*3+k]+=((code>>(16-8*k))&255)as f64;}
  }self.count+=1;
 }
 fn merge(&mut self,b:Self){if b.count==0{return;}self.mono[0]=self.mono[0].min(b.mono[0]);self.mono[1]=self.mono[1].max(b.mono[1]);for c in 0..2{
  self.limits[c*2]=self.limits[c*2].min(b.limits[c*2]);self.limits[c*2+1]=self.limits[c*2+1].max(b.limits[c*2+1]);
  if self.count==0||b.peak[c].abs()>self.peak[c].abs(){self.peak[c]=b.peak[c];}
 }for k in 0..6{self.rgb[k]+=b.rgb[k];}self.count+=b.count;}
}
struct Pyramid{levels:Vec<Vec<Summary>>}
impl Pyramid{
 fn new(source:&Source)->Self{
  let frames=source.samples.len()/source.channels;let mut base=Vec::with_capacity(frames.div_ceil(BLOCK));
  for first in (0..frames).step_by(BLOCK){let mut s=Summary::empty();for i in first..(first+BLOCK).min(frames){s.add(source.stereo(i));}base.push(s);}
  let mut levels=vec![base];while levels.last().unwrap().len()>1{
   let next=levels.last().unwrap().chunks(2).map(|v|{let mut s=v[0];if v.len()>1{s.merge(v[1]);}s}).collect();levels.push(next);
  }Self{levels}
 }
 fn range(&self,source:&Source,mut first:usize,last:usize)->Summary{
  let mut s=Summary::empty();while first<last&&first%BLOCK!=0{s.add(source.stereo(first));first+=1;}
  let mut block=first/BLOCK;let end=last/BLOCK;
  while block<end{let remaining=end-block;let level=(remaining.ilog2()as usize).min(if block==0{usize::MAX}else{block.trailing_zeros()as usize});s.merge(self.levels[level][block>>level]);block+=1<<level;}
  first=first.max(end*BLOCK);while first<last{s.add(source.stereo(first));first+=1;}s
 }
}
pub(super) fn prepare(source:&Source){let _=cached(source);}
struct Cached{source:Weak<crate::workstation::pcm::Storage>,channels:usize,pyramid:Arc<Pyramid>}
fn cached(source:&Source)->Arc<Pyramid>{
 static CACHE:OnceLock<Mutex<Vec<Cached>>>=OnceLock::new();let mut cache=CACHE.get_or_init(||Mutex::new(Vec::new())).lock().unwrap();
 cache.retain(|v|v.source.strong_count()>0);
 if let Some(v)=cache.iter().find(|v|v.channels==source.channels&&v.source.upgrade().is_some_and(|a|Arc::ptr_eq(&a,&source.samples))){return v.pyramid.clone();}
 drop(cache);
 // Cold construction must not hold the cache lock: an already-ready source
 // can be displayed while another source is being analyzed by the worker.
 let pyramid=Arc::new(Pyramid::new(source));
 let mut cache=CACHE.get().unwrap().lock().unwrap();
 if let Some(v)=cache.iter().find(|v|v.channels==source.channels&&v.source.upgrade().is_some_and(|a|Arc::ptr_eq(&a,&source.samples))){return v.pyramid.clone();}
 cache.push(Cached{source:Arc::downgrade(&source.samples),channels:source.channels,pyramid:pyramid.clone()});pyramid
}
/// Exact close-up bytes transition to mean RGB as samples per column increase.
/// Signed extrema remain exact at every zoom; summaries avoid rescanning audio.
pub(super) fn analyze(source:&Source,first:usize,last:usize,columns:usize)->Value {analyze_preview(source,first,last,columns).0}
pub(super) fn analyze_preview(source:&Source,first:usize,last:usize,columns:usize)->(Value,Vec<[f32;2]>) {
 let frames=source.samples.len()/source.channels;let first=first.min(frames);let last=last.min(frames).max(first);
 let count=last-first;let columns=columns.clamp(1,2048);let mut rows=Vec::with_capacity(columns);let mut mono=Vec::with_capacity(columns);let pyramid=cached(source);
 for x in 0..columns{
  let begin=first+x*count/columns;let end=(first+(x+1)*count/columns).max(begin+1).min(last);let s=pyramid.range(source,begin,end);
  let mut code=[0f32;2];let blend=((s.count.max(1)as f64).log2()-3.).clamp(0.,3.)/3.;
  for c in 0..2{let raw=bits(s.peak[c]);let mut packed=0u32;for k in 0..3{let exact=((raw>>(16-8*k))&255)as f64;let mean=s.rgb[c*3+k]/s.count.max(1)as f64;packed|=((exact+(mean-exact)*blend).round()as u32)<<(16-8*k);}code[c]=packed as f32;}
  mono.push(if s.count==0{[0.;2]}else{s.mono});
  let limits=if s.count==0{[0.;4]}else{s.limits};rows.push([limits[0],limits[1],limits[2],limits[3],code[0],code[1],s.peak[0],s.peak[1]]);
 }(json!(rows),mono)
}
pub(super) fn smooth(first:usize,last:usize,columns:usize)->bool{last.saturating_sub(first)>columns.clamp(1,2048)*8}
#[cfg(test)] mod tests{
 use super::*;
 #[test] fn pcm24_rgb_byte_mapping_is_literal(){
  for (sample,expected) in [(0.,0x000000),(0.5,0x400000),(-0.5,0xc00000),(1.,0x7fffff),(-1.,0x800000),(2.,0x7fffff)]{assert_eq!(bits(sample),expected);}
  for signed in [-8388608,-3456789,-1,0,1,1234567,8388607]{let value=signed as f32/8388608.;assert_eq!(bits(value),signed as u32&0xffffff);assert_eq!(bits(value)as f32 as u32,bits(value));}
 }
 #[test] fn pcm24_rgb_keeps_signed_stereo_peaks(){
  let source=Source{sample_rate:48000,channels:2,samples:vec![0.1,0.7,-0.8,0.2,0.4,-0.9].into()};
  let rows=analyze(&source,0,3,1);
  assert_eq!(rows[0][4].as_f64().unwrap(),bits(-0.8)as f64);assert_eq!(rows[0][5].as_f64().unwrap(),bits(-0.9)as f64);
  assert_eq!(rows[0][6],-0.8f32);assert_eq!(rows[0][7],-0.9f32);
 }
 #[test] fn pcm24_rgb_close_view_uses_each_actual_sample(){
  let source=Source{sample_rate:48000,channels:1,samples:vec![0.,0.25,-0.5,0.75].into()};
  let rows=analyze(&source,0,4,4);
  for (i,value) in source.samples.iter().enumerate(){assert_eq!(rows[i][4].as_f64().unwrap(),bits(*value)as f64);assert_eq!(rows[i][4],rows[i][5]);assert_eq!(rows[i][0],rows[i][1]);}
  let zoom=analyze(&source,2,3,512);assert!(zoom.as_array().unwrap().iter().all(|r|r[4].as_f64().unwrap()==bits(-0.5)as f64));
 }

 #[test] fn pcm24_rgb_wide_view_averages_bytes_and_preserves_extrema(){
  let source=Source{sample_rate:48000,channels:1,samples:(0..256).map(|i|if i%2==0{0.5}else{-0.5}).collect::<Vec<_>>().into()};
  let row=analyze(&source,0,256,1);assert_eq!(row[0][4].as_f64(),Some(0x800000 as f64));assert_eq!(row[0][0],-0.5);assert_eq!(row[0][1],0.5);assert!(smooth(0,256,1));assert!(!smooth(0,8,1));
 }
 #[test] fn pcm24_rgb_cached_ranges_match_direct_sums(){
  let source=Source{sample_rate:48000,channels:2,samples:(0..8192).map(|i|((i as f32*0.071).sin())*0.83).collect::<Vec<_>>().into()};
  let p=cached(&source);assert!(Arc::ptr_eq(&p,&cached(&source)));
  for (a,b) in [(0,4096),(1,4095),(63,65),(65,65),(17,31),(128,3073),(4095,4096)]{
   let actual=p.range(&source,a,b);let mut direct=Summary::empty();for i in a..b{direct.add(source.stereo(i));}
   assert_eq!(actual.mono,direct.mono);assert_eq!(actual.count,direct.count);assert_eq!(actual.limits,direct.limits);assert_eq!(actual.peak,direct.peak);assert_eq!(actual.rgb,direct.rgb);
  }
  let independent=Source{samples:source.samples.to_vec().into(),..source.clone()};assert!(!Arc::ptr_eq(&p,&cached(&independent)));
 }
 #[test] fn pcm24_rgb_zoom_summary_benchmark(){
  let source=Source{sample_rate:48000,channels:1,samples:(0..2_880_000).map(|i|(i as f32*0.017).sin()*0.9).collect::<Vec<_>>().into()};
  let start=std::time::Instant::now();let _=analyze(&source,0,2_880_000,512);let cold=start.elapsed();
  let start=std::time::Instant::now();for n in 0..20{let _=analyze(&source,n*100,2_880_000-n*100,512);}let warm=start.elapsed()/20;
  eprintln!("PCM24 60-second source: cold {:?}, cached zoom {:?}",cold,warm);
 }
}

//! Independent device-time mono histories. Only the preparation consumer writes;
//! callback work remains the bounded SPSC copy in Audio/InputCapture.rs.
use std::{collections::{BTreeMap, BTreeSet, VecDeque}, sync::Arc};
use serde_json::{Value, json};
pub(crate) const MAX_HISTORY_BYTES: u64 = 3 * 1024 * 1024 * 1024;
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Source { Input(usize), Matrix(usize) }
impl Source {
    pub(crate) fn key(self)->String {match self {Self::Input(i)=>format!("input:{i}"),Self::Matrix(i)=>format!("matrix:{i}")}}
    pub(crate) fn parse(key:&str)->Result<Self,String>{let (kind,index)=key.split_once(':').ok_or("Select a capture source")?;let i=index.parse::<usize>().map_err(|_|"Invalid capture source")?;match kind {"input" if i<32=>Ok(Self::Input(i)),"matrix" if i<4=>Ok(Self::Matrix(i)),_=>Err("Invalid capture source".into())}}
    pub(crate) fn label(self)->String {match self {Self::Input(i)=>format!("INPUT {}",i+1),Self::Matrix(i)=>["L","S","FF","R"][i].into()}}
}
#[derive(Clone)]
struct Block { first:u64, samples:Arc<[f32]>, peak:[f32;2] }
struct Ring { blocks:VecDeque<Block>, first:u64, head:u64 }
impl Ring {
    fn new(head:u64)->Self{Self{blocks:VecDeque::new(),first:head,head}}
    fn trim(&mut self,capacity:u64){self.first=self.first.max(self.head.saturating_sub(capacity));while self.blocks.front().is_some_and(|b|b.first+b.samples.len()as u64<=self.first){self.blocks.pop_front();}}
    fn push(&mut self,first:u64,samples:&[f32],capacity:u64)->Result<(),String>{
        let end=first.checked_add(samples.len()as u64).ok_or("Capture clock overflow")?;
        if samples.len()>4096||samples.iter().any(|s|!s.is_finite()){return Err("Invalid capture listener block".into())}
        if first!=self.head{self.blocks.clear();self.first=first;}
        self.blocks.push_back(Block{first,samples:Arc::from(samples),peak:samples.iter().fold([1f32,-1f32],|p,&s|[p[0].min(s),p[1].max(s)])});self.head=end;self.trim(capacity);Ok(())
    }
    fn sample(&self,frame:u64)->Option<f32>{if frame<self.first||frame>=self.head{return None;}let b=self.blocks.iter().find(|b|frame>=b.first&&frame<b.first+b.samples.len()as u64)?;Some(b.samples[(frame-b.first)as usize])}
    fn snapshot(&self,first:u64,end:u64,rate:u32)->Result<Copy,String>{
        if first<self.first||end>self.head||first>=end{return Err("Selected history is no longer available".into());}
        Ok(Copy{first,end,rate,blocks:self.blocks.iter().filter(|b|b.first<end&&b.first+b.samples.len()as u64>first).cloned().collect()})
    }
}
/// Immutable block references retain an exact selection while capture wraps.
pub(crate) struct Copy {pub first:u64,pub end:u64,pub rate:u32,blocks:Vec<Block>}
impl Copy {
    pub(crate) fn read(&self,first:u64,count:usize)->Result<Vec<f32>,String>{
        let end=first.checked_add(count as u64).ok_or("Capture read overflow")?;
        if first<self.first||end>self.end{return Err("Capture read is outside its snapshot".into());}
        let mut out=Vec::with_capacity(count);let mut at=first;
        for b in &self.blocks {let lo=at.max(b.first);let hi=end.min(b.first+b.samples.len()as u64);if hi<=lo{continue;}if lo!=at{return Err("Capture history contains a gap".into());}out.extend_from_slice(&b.samples[(lo-b.first)as usize..(hi-b.first)as usize]);at=hi;if at==end{break;}}
        if at!=end{return Err("Capture history contains a gap".into());}Ok(out)
    }
}
pub(crate) struct Listeners {rate:u32,seconds:u32,rings:BTreeMap<Source,Ring>,enabled:BTreeSet<Source>,clock:Option<u64>}
impl Default for Listeners {fn default()->Self{Self{rate:0,seconds:300,rings:BTreeMap::new(),enabled:BTreeSet::new(),clock:None}}}
impl Listeners {
    pub(crate) fn enabled(&self,source:Source)->bool{self.enabled.contains(&source)}
    pub(crate) fn rate(&self)->u32{self.rate}
    pub(crate) fn seconds(&self)->u32{self.seconds}
    pub(crate) fn sources(&self)->Vec<Source>{self.enabled.iter().copied().collect()}
    pub(crate) fn bounds(&self,source:Source)->Option<(u64,u64)>{self.rings.get(&source).map(|r|(r.first,r.head))}
    pub(crate) fn configure(&mut self,rate:u32,seconds:u32,sources:&[Source],head:u64)->Result<(),String>{
        if !(8000..=192000).contains(&rate)||![300,600,1200].contains(&seconds){return Err("Choose 5, 10 or 20 minutes with an active audio device".into());}
        if sources.len()>36||sources.iter().any(|s|match s{Source::Input(i)=>*i>=32,Source::Matrix(i)=>*i>=4}){return Err("Invalid capture source".into());}
        let enabled:BTreeSet<_>=sources.iter().copied().collect();
        let retained:BTreeSet<_>=self.rings.keys().copied().chain(enabled.iter().copied()).collect();
        if rate as u64*seconds as u64*retained.len()as u64*4>MAX_HISTORY_BYTES{return Err("History memory limit: clear unused sources or choose fewer listeners / a shorter duration".into());}
        if self.rate!=0&&self.rate!=rate{self.rings.clear();}
        self.rate=rate;self.seconds=seconds;
        for &source in &enabled{self.rings.entry(source).or_insert_with(||Ring::new(head));}
        for r in self.rings.values_mut(){r.trim(rate as u64*seconds as u64);}
        self.enabled=enabled;Ok(())
    }
    pub(crate) fn begin_block(&mut self,rate:u32,_epoch:Option<u64>,head:u64){
        // Transport generations change on seek/loop. Only a device-clock rewind
        // or sample-rate change invalidates device-time history.
        if self.rate!=0&&(self.rate!=rate||self.clock.is_some_and(|previous|head<previous)){for ring in self.rings.values_mut(){*ring=Ring::new(head);}self.rate=rate;}
        self.rate=rate;self.clock=Some(head);
    }
    pub(crate) fn push(&mut self,source:Source,first:u64,samples:&[f32])->Result<(),String>{if self.enabled(source){if let Some(r)=self.rings.get_mut(&source){r.push(first,samples,self.rate as u64*self.seconds as u64)?;}}Ok(())}
    pub(crate) fn clear(&mut self,source:Source){if !self.enabled(source){self.rings.remove(&source);}else if let Some(r)=self.rings.get_mut(&source){*r=Ring::new(r.head);}}
    pub(crate) fn snapshot(&self,source:Source,first:u64,end:u64)->Result<Copy,String>{self.rings.get(&source).ok_or("No history for this source")?.snapshot(first,end,self.rate)}
    pub(crate) fn read(&self,source:Source,first:u64,end:u64)->Result<Vec<f32>,String>{if end.saturating_sub(first)>65536{return Err("Capture read exceeds 65536 frames".into());}self.snapshot(source,first,end)?.read(first,(end-first)as usize)}
    pub(crate) fn status(&self,selected:Source,inputs:&[String],columns:usize)->Value{
        let visible:BTreeSet<_>=(0..inputs.len().min(32)).map(Source::Input).chain((0..4).map(Source::Matrix)).chain(self.rings.keys().copied()).collect();
        let sources:Vec<_>=visible.into_iter().map(|s|{let (first,end)=self.bounds(s).unwrap_or((0,0));json!({"key":s.key(),"label":s.label(),"available":match s{Source::Input(i)=>i<inputs.len(),Source::Matrix(_)=>true},"name":match s{Source::Input(i)=>inputs.get(i).cloned().unwrap_or_else(||format!("Input {} (disconnected)",i+1)),Source::Matrix(_)=>format!("Matrix {}",s.label())},"enabled":self.enabled(s),"first_frame":first,"end_frame":end,"seconds":if self.rate>0{(end-first)as f64/self.rate as f64}else{0.}})}).collect();
        let (first,end)=self.bounds(selected).unwrap_or((0,0));let cols=columns.clamp(1,512);let mut waveform=Vec::new();
        if let Some(r)=self.rings.get(&selected).filter(|r|r.head>r.first){
            // Each block is visited once; display work never scans minutes of PCM.
            let mut peaks=vec![[1f32,-1f32];cols];for b in &r.blocks {let lo=b.first.max(first);let hi=(b.first+b.samples.len()as u64).min(end);if hi<=lo{continue;}let [min,max]=if lo==b.first&&hi==b.first+b.samples.len()as u64{b.peak}else{b.samples[(lo-b.first)as usize..(hi-b.first)as usize].iter().fold([1f32,-1f32],|p,&s|[p[0].min(s),p[1].max(s)])};let a=((lo-first)as u128*cols as u128/(end-first)as u128)as usize;let z=(((hi-1-first)as u128*cols as u128/(end-first)as u128)as usize).min(cols-1);for p in &mut peaks[a.min(cols-1)..=z]{p[0]=p[0].min(min);p[1]=p[1].max(max);}}
            waveform=peaks.into_iter().map(|p|if p[0]<=p[1]{p}else{[0.;2]}).collect();
        }
        json!({"sample_rate":self.rate,"memory_seconds":self.seconds,"sources":sources,"selected":selected.key(),"label":selected.label(),"enabled":self.enabled(selected),"first_frame":first,"end_frame":end,"waveform":waveform,"available_seconds":if self.rate>0{(end-first)as f64/self.rate as f64}else{0.}})
    }
}
#[cfg(test)] mod tests{
 use super::*;
 #[test]fn independent_wrap_gap_and_snapshot_survive_clear(){let mut a=Ring::new(10);let mut b=Ring::new(10);a.push(10,&[1.,2.,3.],4).unwrap();b.push(10,&[7.,8.,9.],4).unwrap();a.push(13,&[4.,5.],4).unwrap();assert_eq!(a.snapshot(11,15,8000).unwrap().read(11,4).unwrap(),[2.,3.,4.,5.]);assert_eq!(b.sample(10),Some(7.));let copy=a.snapshot(11,15,8000).unwrap();a.push(20,&[6.],4).unwrap();assert!(a.snapshot(14,21,8000).is_err());assert_eq!(copy.read(11,4).unwrap(),[2.,3.,4.,5.]);}
 #[test]fn disabling_preserves_history_and_duration_changes_preserve_it(){let mut h=Listeners::default();h.configure(8000,300,&[Source::Input(0),Source::Matrix(0)],0).unwrap();h.push(Source::Input(0),0,&[0.1;4]).unwrap();h.push(Source::Matrix(0),0,&[0.8;4]).unwrap();h.configure(8000,600,&[Source::Matrix(0)],4).unwrap();assert!(!h.enabled(Source::Input(0)));assert_eq!(h.read(Source::Input(0),0,4).unwrap(),[0.1;4]);assert_eq!(h.read(Source::Matrix(0),0,4).unwrap(),[0.8;4]);}
}

#[cfg(test)] mod capture_history_duration_tests {
 use super::*;
 #[test]fn twenty_minute_history_rolls_without_transport_seek_reset(){let mut h=Listeners::default();h.configure(8000,1200,&[Source::Matrix(0)],0).unwrap();let chunk=[0.25;4000];for i in 0..2402u64{h.begin_block(8000,Some(i%3),i*4000);h.push(Source::Matrix(0),i*4000,&chunk).unwrap();}assert_eq!(h.bounds(Source::Matrix(0)),Some((8000,9_608_000)));assert_eq!(h.read(Source::Matrix(0),8000,8004).unwrap(),[0.25;4]);let status=h.status(Source::Matrix(0),&[],240);assert_eq!(status["available_seconds"],1200.);assert_eq!(status["waveform"].as_array().unwrap().len(),240);h.begin_block(8000,Some(99),0);assert_eq!(h.bounds(Source::Matrix(0)),Some((0,0)));}
 #[test]fn invalid_config_is_atomic_and_clearing_disabled_source_frees_budget(){let mut h=Listeners::default();h.configure(48000,300,&[Source::Input(0)],0).unwrap();h.push(Source::Input(0),0,&[0.3;4]).unwrap();let too_many:Vec<_>=(0..32).map(Source::Input).chain((0..4).map(Source::Matrix)).collect();assert!(h.configure(192000,1200,&too_many,4).is_err());assert!(h.enabled(Source::Input(0)));assert_eq!(h.read(Source::Input(0),0,4).unwrap(),[0.3;4]);h.configure(48000,300,&[],4).unwrap();h.clear(Source::Input(0));assert!(h.bounds(Source::Input(0)).is_none());}
}

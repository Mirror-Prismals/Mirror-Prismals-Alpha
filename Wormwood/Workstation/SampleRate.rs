//! Band-limited source conversion on control/preparation threads.
use super::playback::Source;
pub(super) fn convert(source:&Source, rate:u32)->Result<Source,String>{
 if source.sample_rate==rate{return Ok(source.clone());}
 let frames=source.samples.len()/source.channels;
 let count=(frames as f64*rate as f64/source.sample_rate as f64).round() as usize;
 if count==0 || count.checked_mul(source.channels).is_none_or(|n|n>super::drum_sample::MAX_TIMELINE_VALUES){return Err("Converted audio exceeds source capacity".into());}
 let mut samples=Vec::with_capacity(count*source.channels);
 for i in 0..count {let value=sample(source,i as f64*source.sample_rate as f64/rate as f64,rate,None);samples.extend_from_slice(&value[..source.channels]);}
 Ok(Source{sample_rate:rate,channels:source.channels,samples:samples.into()})
}
pub(super) fn sample(source:&Source, position:f64, rate:u32, loop_range:Option<[usize;2]>)->[f32;2]{
 let frames=source.samples.len()/source.channels;
 let center=position.floor() as i64;let cutoff=(rate as f64/source.sample_rate as f64).min(1.);
 let mut out=[0.;2];let mut sum=0.;
 for tap in -31..=32 {let n=center+tap;let d=n as f64-position;if d.abs()>=32.{continue;}
 let x=std::f64::consts::PI*d*cutoff;
 let weight=cutoff*if x.abs()<1e-10{1.}else{x.sin()/x}*(0.5+0.5*(std::f64::consts::PI*d/32.).cos());sum+=weight;
 let at=if let Some([a,b])=loop_range {a as i64+(n-a as i64).rem_euclid((b-a)as i64)}else{n.clamp(0,frames as i64-1)} as usize;
 let s=source.stereo(at);for ch in 0..2 {out[ch]+=s[ch] as f64*weight;}
 }
 out.map(|v|(v/sum)as f32)
}

#[cfg(test)]mod tests{use super::*;
 #[test]fn conversion_preserves_duration_stereo_and_suppresses_aliasing(){let s=Source{sample_rate:48000,channels:2,samples:(0..4800).flat_map(|i|{let x=(std::f32::consts::TAU*18000.*i as f32/48000.).sin();[x,-x]}).collect::<Vec<_>>().into()};let r=convert(&s,24000).unwrap();assert_eq!(r.samples.len(),4800);assert_eq!(s.sample_rate,48000);let rms=(r.samples[100..4700].iter().map(|v|v*v).sum::<f32>()/4600.).sqrt();assert!(rms<0.02,"alias rms {rms}");for f in r.samples.chunks_exact(2){assert!((f[0]+f[1]).abs()<1e-6);}}
 #[test]fn same_rate_keeps_exact_shared_samples(){let s=Source{sample_rate:44100,channels:1,samples:vec![0.,0.5,-0.5].into()};let r=convert(&s,44100).unwrap();assert!(std::sync::Arc::ptr_eq(&s.samples,&r.samples));}
}

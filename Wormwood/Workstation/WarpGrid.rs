//! Clip-owned beat coordinates projected through the authored source/time map.
use serde_json::Value;
fn interpolate(entry:&Value,value:f64,from:&str,to:&str)->Option<f64>{
 let markers=entry["markers"].as_array()?;if markers.len()<2{return None;}
 let i=markers.partition_point(|m|m[from].as_f64().unwrap_or(f64::INFINITY)<=value).clamp(1,markers.len()-1);
 let a=&markers[i-1];let b=&markers[i];let x=a[from].as_f64()?;let span=b[from].as_f64()?-x;
 if span<=0.{return None;}let y=a[to].as_f64()?;let result=y+(value-x)/span*(b[to].as_f64()?-y);
 result.is_finite().then_some(result)
}
pub(crate) fn source_at(entry:&Value,seconds:f64)->Option<f64>{
 if entry["enabled"]==false{return Some((entry["source_offset"].as_f64()?+seconds)*entry["sample_rate"].as_f64()?);}
 interpolate(entry,seconds,"destination_seconds","source_frame")
}
pub(crate) fn time_at(entry:&Value,source:f64)->Option<f64>{
 if entry["enabled"]==false{return Some(source/entry["sample_rate"].as_f64()?-entry["source_offset"].as_f64()?);}
 interpolate(entry,source,"source_frame","destination_seconds")
}
/// Bounded visible beat lines, decimated at distant zoom levels. Beat zero is
/// the author's beat one; negative values retain pickup material before it.
pub(crate) fn lines(entry:&Value,lo:f64,hi:f64,pixels:f64)->Vec<(f64,i64)>{
 let mut result=Vec::new();if entry["clip_local"]!=true||hi<=lo||pixels<=0.{return result;}
 let Some(bpm)=entry["bpm"].as_f64().filter(|v|v.is_finite()&&*v>=20.&&*v<=400.)else{return result;};
 let rate=entry["sample_rate"].as_f64().unwrap_or(48000.);let origin=entry["beat_one_source"].as_f64().unwrap_or(0.);let step=60.*rate/bpm;
 let (Some(first),Some(last))=(source_at(entry,lo),source_at(entry,hi))else{return result;};
 let a=((first-origin)/step).ceil() as i64;let b=((last-origin)/step).floor() as i64;if b<a{return result;}
 let stride=(((b-a+1)as f64/(pixels/18.).clamp(1.,256.)).ceil()as i64).max(1);
 let start=a.div_euclid(stride)*stride;let mut beat=start;
 while beat<=b&&result.len()<258 {
  if let Some(t)=time_at(entry,origin+beat as f64*step).filter(|t|*t>=lo&&*t<=hi){result.push((t,beat));}
  let Some(next)=beat.checked_add(stride)else{break;};beat=next;
 }
 if a<=0&&b>=0&&!result.iter().any(|x|x.1==0){if let Some(t)=time_at(entry,origin){result.push((t,0));}}
 result
}

/// Re-bin source extrema into destination time, retaining peaks on compression.
pub(crate) fn remap_wave(entry:&Value,wave:&Value,source_view:[f64;2],view:[f64;2],duration:f64)->Value{
 let Some(rows)=wave.as_array().filter(|r|!r.is_empty())else{return wave.clone();};
 let offset=entry["source_offset"].as_f64().unwrap_or(0.)*entry["sample_rate"].as_f64().unwrap_or(48000.);
 let end=entry["markers"].as_array().and_then(|a|a.last()).and_then(|m|m["source_frame"].as_f64()).unwrap_or(offset+1.);
 let source_span=(end-offset).max(1.);let width=(source_view[1]-source_view[0]).max(1e-12);
 let count=rows.len();let mut result=Vec::with_capacity(count);
 for i in 0..count{
  let coordinate=|j:usize|{let t=(view[0]+(view[1]-view[0])*j as f64/count as f64)*duration;
   let source=source_at(entry,t).unwrap_or(offset);(((source-offset)/source_span-source_view[0])/width*count as f64).clamp(0.,count as f64)};
  let first=(coordinate(i).floor()as usize).min(count-1);let last=(coordinate(i+1).ceil()as usize).max(first+1).min(count);
  let Some(mut row)=rows[first].as_array().cloned()else{return wave.clone();};
  for next in &rows[first+1..last]{for c in 0..row.len().min(4){if let(Some(a),Some(b))=(row[c].as_f64(),next[c].as_f64()){row[c]=Value::from(if c%2==0{a.min(b)}else{a.max(b)});}}}
  result.push(Value::Array(row));
 }
 Value::Array(result)
}

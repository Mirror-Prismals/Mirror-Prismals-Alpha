//! Cyclic CC motion. Phase is kept unwrapped until the target adapter chooses
//! its representation; no interpolation ever crosses a normalized wrap seam.
use serde::{Deserialize, Serialize};
use serde_json::{Value,json};
const MAX_POINTS:usize=256;
const MAX_SECONDS:f64=86_400.;
const MAX_TURNS:f64=1_000_000_000.;
#[derive(Clone,Copy,Debug,Serialize,Deserialize)]
pub(super) struct Point { pub offset_seconds:f64,pub value:f64 }
#[derive(Clone,Debug)]
pub(super) struct Curve { pub points:Vec<Point>, area:Vec<f64> }
impl Serialize for Curve {fn serialize<S:serde::Serializer>(&self,s:S)->Result<S::Ok,S::Error>{self.points.serialize(s)}}
impl<'de> Deserialize<'de> for Curve {fn deserialize<D:serde::Deserializer<'de>>(d:D)->Result<Self,D::Error>{Ok(Self::new(Vec::<Point>::deserialize(d)?))}}
impl Curve {
 fn new(points:Vec<Point>)->Self{let mut area=vec![0.;points.len()];for i in 1..points.len(){area[i]=area[i-1]+(points[i].offset_seconds-points[i-1].offset_seconds)*(points[i].value+points[i-1].value)*0.5;}Self{points,area}}
 fn before(&self,time:f64)->usize{self.points.partition_point(|p|p.offset_seconds<=time).saturating_sub(1)}
 fn value(&self,time:f64)->f64{
  let i=self.before(time);let a=self.points[i];
  if time<=a.offset_seconds||i+1==self.points.len(){return a.value;}
  let b=self.points[i+1];a.value+(b.value-a.value)*(time-a.offset_seconds)/(b.offset_seconds-a.offset_seconds)
 }
 fn integral(&self,time:f64)->f64{
  if time<=0.{return 0.;}let first=self.points[0];
  if time<=first.offset_seconds{return first.value*time;}
  let i=self.before(time);let a=self.points[i];let dt=time-a.offset_seconds;
  first.value*first.offset_seconds+self.area[i]+dt*(a.value+self.value(time))*0.5
 }
 fn shifted(&self,start:f64,duration:f64,addition:f64)->Self{
  let mut points=self.points.iter().filter(|p|p.offset_seconds>=start&&p.offset_seconds<=start+duration).map(|p|Point{offset_seconds:p.offset_seconds-start,value:p.value+addition}).collect::<Vec<_>>();
  let first=self.value(start)+addition;let last=self.value(start+duration)+addition;
  if points.first().is_none_or(|p|p.value!=first){points.insert(0,Point{offset_seconds:0.,value:first});}
  if points.last().is_none_or(|p|p.value!=last){points.push(Point{offset_seconds:duration,value:last});}
  Self::new(points)
 }
}
#[derive(Clone,Debug,Default,Serialize,Deserialize)]
pub(super) struct Controls {
 #[serde(skip_serializing_if="Option::is_none",default)] pub position_turns:Option<Curve>,
 #[serde(skip_serializing_if="Option::is_none",default)] pub speed_turns_per_second:Option<Curve>,
 #[serde(skip_serializing_if="Option::is_none",default)] pub depth:Option<Curve>,
 #[serde(skip_serializing_if="Option::is_none",default)] pub offset:Option<Curve>,
}
#[derive(Clone,Copy,Debug,PartialEq,Default,Serialize,Deserialize)]
#[serde(rename_all="lowercase")]
pub(super) enum Output {#[default] Wrapped, Continuous}
#[derive(Clone,Debug,Serialize,Deserialize)]
pub(super) struct Generator {
 pub position_turns:f64,
 pub speed_turns_per_second:f64,
 pub depth:f64,
 pub offset:f64,
 #[serde(default)] pub output:Output,
 #[serde(default)] pub controls:Controls,
}
impl Default for Generator {fn default()->Self{Self{position_turns:0.,speed_turns_per_second:0.25,depth:1.,offset:0.,output:Output::Wrapped,controls:Controls::default()}}}
#[derive(Clone,Copy,Debug)]
pub(super) struct Sample {pub phase_turns:f64,pub continuous:f64,pub wrapped:f64}
impl Generator {
 pub(super) fn snapshot(&self)->Value{json!(self)}
 pub(super) fn evaluate(&self,time:f64)->Sample{
  let time=if time.is_finite(){time.max(0.)}else{0.};
  let position=self.controls.position_turns.as_ref().map_or(self.position_turns,|c|c.value(time));
  let rotation=self.controls.speed_turns_per_second.as_ref().map_or(self.speed_turns_per_second*time,|c|c.integral(time));
  let phase_turns=position+rotation;
  let continuous=self.controls.offset.as_ref().map_or(self.offset,|c|c.value(time))+self.controls.depth.as_ref().map_or(self.depth,|c|c.value(time))*phase_turns;
  Sample{phase_turns,continuous,wrapped:continuous.rem_euclid(1.)}
 }
 pub(super) fn output_value(&self,time:f64)->f64{let value=self.evaluate(time);match self.output{Output::Wrapped=>value.wrapped,Output::Continuous=>value.continuous}}
 pub(super) fn point_count(&self)->usize{[&self.controls.position_turns,&self.controls.speed_turns_per_second,&self.controls.depth,&self.controls.offset].into_iter().flatten().map(|c|c.points.len()).sum()}
 /// Retain phase and all parameter motion when trimming/splitting a clip.
 pub(super) fn trimmed(&self,start:f64,duration:f64)->Self{
  let addition=self.controls.speed_turns_per_second.as_ref().map_or(self.speed_turns_per_second*start,|c|c.integral(start));
  let mut out=self.clone();out.position_turns+=addition;
  out.controls.position_turns=self.controls.position_turns.as_ref().map(|c|c.shifted(start,duration,addition));
  out.controls.speed_turns_per_second=self.controls.speed_turns_per_second.as_ref().map(|c|c.shifted(start,duration,0.));
  out.controls.depth=self.controls.depth.as_ref().map(|c|c.shifted(start,duration,0.));
  out.controls.offset=self.controls.offset.as_ref().map(|c|c.shifted(start,duration,0.));out
 }
}
fn number(v:&Value,key:&str,default:f64,bound:f64)->Result<f64,String>{
 if v.get(key).is_none(){return Ok(default);}v[key].as_f64().filter(|x|x.is_finite()&&x.abs()<=bound).ok_or_else(||format!("3D CC {key} must be finite within ±{bound}"))
}
fn curve(v:&Value,key:&str,duration:f64,bound:f64)->Result<Option<Curve>,String>{
 let Some(value)=v.get(key)else{return Ok(None);};let points=value.as_array().filter(|p|!p.is_empty()&&p.len()<=MAX_POINTS).ok_or_else(||format!("3D CC {key} control needs 1..={MAX_POINTS} points"))?;
 let mut result=Vec::with_capacity(points.len());
 for p in points{
  let time=p["offset_seconds"].as_f64().filter(|t|t.is_finite()&&*t>=0.&&*t<=duration).ok_or("3D CC control time is outside the clip")?;
  let value=p["value"].as_f64().filter(|v|v.is_finite()&&v.abs()<=bound).ok_or("3D CC control value is out of range")?;
  if result.last().is_some_and(|p:&Point|p.offset_seconds>=time){return Err("3D CC control times must be strictly increasing".into());}result.push(Point{offset_seconds:time,value});
 }Ok(Some(Curve::new(result)))
}
pub(super) fn parse(v:&Value,duration:f64)->Result<Generator,String>{
 if !duration.is_finite()||!(0.000001..=MAX_SECONDS).contains(&duration){return Err("3D CC duration is outside the document bounds".into());}
 if v.is_null(){return Ok(Generator::default());}if !v.is_object(){return Err("3D CC generator must be an object".into());}
 let output=match v.get("output").and_then(Value::as_str){None if v.get("output").is_none()=>Output::Wrapped,Some("wrapped")=>Output::Wrapped,Some("continuous")=>Output::Continuous,_=>return Err("3D CC output must be wrapped or continuous".into())};
 let controls=v.get("controls").cloned().unwrap_or(json!({}));if !controls.is_object(){return Err("3D CC controls must be an object".into());}
 if controls.as_object().unwrap().keys().any(|k|!matches!(k.as_str(),"position_turns"|"speed_turns_per_second"|"depth"|"offset")){return Err("Unknown 3D CC control".into());}
 Ok(Generator{position_turns:number(v,"position_turns",0.,MAX_TURNS)?,speed_turns_per_second:number(v,"speed_turns_per_second",0.25,64.)?,depth:number(v,"depth",1.,16.)?,offset:number(v,"offset",0.,16.)?,output,controls:Controls{position_turns:curve(&controls,"position_turns",duration,MAX_TURNS)?,speed_turns_per_second:curve(&controls,"speed_turns_per_second",duration,64.)?,depth:curve(&controls,"depth",duration,16.)?,offset:curve(&controls,"offset",duration,16.)?}})
}
#[cfg(test)]mod tests{
 use super::*;
 fn near(a:f64,b:f64){assert!((a-b).abs()<1e-10,"{a} != {b}");}
 #[test]fn phase_stays_continuous_at_wrap_and_reverse_is_correct(){let g=parse(&json!({"position_turns":0.9,"speed_turns_per_second":1.}),2.).unwrap();near(g.evaluate(0.2).continuous,1.1);near(g.evaluate(0.2).wrapped,0.1);let g=parse(&json!({"speed_turns_per_second":-1.}),2.).unwrap();near(g.evaluate(0.2).continuous,-0.2);near(g.evaluate(0.2).wrapped,0.8);}
 #[test]fn speed_automation_integrates_exactly_and_seek_is_deterministic(){let g=parse(&json!({"controls":{"speed_turns_per_second":[{"offset_seconds":0.,"value":0.},{"offset_seconds":4.,"value":2.}]}}),8.).unwrap();near(g.evaluate(4.).phase_turns,4.);near(g.evaluate(2.).phase_turns,1.);near(g.evaluate(6.).phase_turns,8.);near(g.evaluate(2.).phase_turns,1.);}
 #[test]fn trimmed_generator_preserves_all_controls_and_persisted_phase(){let g=parse(&json!({"controls":{"position_turns":[{"offset_seconds":0.,"value":0.},{"offset_seconds":6.,"value":2.}],"speed_turns_per_second":[{"offset_seconds":0.,"value":-1.},{"offset_seconds":6.,"value":2.}],"depth":[{"offset_seconds":1.,"value":0.2},{"offset_seconds":5.,"value":0.8}],"offset":[{"offset_seconds":0.,"value":-0.1},{"offset_seconds":6.,"value":0.1}]}}),6.).unwrap();let trimmed=g.trimmed(2.,3.);let restored=parse(&trimmed.snapshot(),3.).unwrap();for i in 0..=30{let t=i as f64/10.;near(g.evaluate(t+2.).continuous,restored.evaluate(t).continuous);}}
 #[test]fn rejects_bad_parameters_and_control_arrays(){for bad in [json!({"speed_turns_per_second":65.}),json!({"output":"sine"}),json!({"depth":null}),json!({"controls":{"speed_turns_per_second":[{"offset_seconds":1.,"value":1.},{"offset_seconds":1.,"value":2.}]}})]{assert!(parse(&bad,2.).is_err());}}
}

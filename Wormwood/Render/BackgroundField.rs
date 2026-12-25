//! Cardinal's display-only pressure/ripple equations and stereo XY raster.
pub(super) struct Field{pub mode:String,previous:Vec<f32>,current:Vec<f32>,next:Vec<f32>,pixels:Vec<[f32;4]>,step:u64,last:std::time::Instant,accumulator:f64,pointer:[f32;2]}
impl Field {
 pub fn new()->Self{Self{mode:String::new(),previous:vec![0.;40000],current:vec![0.;40000],next:vec![0.;40000],pixels:vec![[0.;4];40000],step:0,last:std::time::Instant::now(),accumulator:0.,pointer:[0.5;2]}}
 pub fn reset(&mut self,source:&str){self.mode=if source.contains("simulation: pressure"){"pressure"}else if source.contains("simulation: water"){"water"}else if source.contains("simulation: oscilloscope"){"oscilloscope"}else{""}.into();self.previous.fill(0.);self.current.fill(0.);self.next.fill(0.);self.step=0;self.accumulator=0.;self.last=std::time::Instant::now();}
 pub fn update(&mut self,audio:&[[f32;4]],_time:f32)->&[[f32;4]]{
  let dt=self.last.elapsed().as_secs_f64().min(0.1);self.last=std::time::Instant::now();
  if self.mode=="oscilloscope"{self.pixels.fill([0.,0.,0.,1.]);let point=|i:usize|{let a=audio[i];let pair=[a[0].clamp(-1.,1.),a[1].clamp(-1.,1.)];[(0.5+pair[0]*0.43)*199.,(0.5-pair[1]*0.43)*199.]};
   for i in 0..audio.len()-1{let a=point(i);let b=point(i+1);let steps=((a[0]-b[0]).abs().max((a[1]-b[1]).abs()).ceil()as usize).clamp(1,400);let fade=i as f32/audio.len()as f32;for j in 0..=steps{let t=j as f32/steps as f32;let x=(a[0]+(b[0]-a[0])*t).round().clamp(0.,199.)as usize;let y=(a[1]+(b[1]-a[1])*t).round().clamp(0.,199.)as usize;self.pixels[y*200+x]=[0.05+0.20*fade,1.,0.08+0.28*(1.-fade),1.];}}
  }else if self.mode=="pressure"||self.mode=="water"{
   self.accumulator=(self.accumulator+dt).min(0.1);let energy=audio.iter().map(|v|(v[0]*v[0]+v[1]*v[1])as f64).sum::<f64>()/(audio.len()*2)as f64;let dba=(20.*(energy.sqrt()/0.000020+1e-12).log10()).clamp(30.,100.);let amplitude=if energy==0.{0.}else{(1e-5*10f64.powf((dba-30.)/20.)).clamp(1e-5,1e-3)as f32};
   if self.mode=="water"{let p=crate::workstation::background::pointer();let distance=((p[0]-self.pointer[0]).powi(2)+(p[1]-self.pointer[1]).powi(2)).sqrt();if distance>0.003{let i=(p[1].clamp(0.,0.999)*200.)as usize*200+(p[0].clamp(0.,0.999)*200.)as usize;let amount=(distance*2000.).min(100.);self.current[i]+=amount;self.previous[i]+=amount;self.pointer=p;}}
   while self.accumulator>=1./60.{if self.mode=="pressure"{self.current[20100]+=amplitude*(std::f32::consts::TAU*1000.*self.step as f32*(0.25/200.)/(2.*343.)).sin();}self.next.fill(0.);for y in 1..199{for x in 1..199{let i=y*200+x;let sum=self.current[i-1]+self.current[i+1]+self.current[i-200]+self.current[i+200];self.next[i]=if self.mode=="water"{(sum*0.5-self.previous[i])*0.995}else{(2.*self.current[i]-self.previous[i]+0.25*(sum-4.*self.current[i]))*0.995};}}std::mem::swap(&mut self.previous,&mut self.current);std::mem::swap(&mut self.current,&mut self.next);self.step+=1;self.accumulator-=1./60.;}
   for (out,&p)in self.pixels.iter_mut().zip(&self.current){*out=[p,0.,0.,1.];}
  }
  &self.pixels
 }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn silent_scope_has_no_synthetic_motion() {
        let mut field=Field::new();
        field.reset("// simulation: oscilloscope");
        let pixels=field.update(&[[0.;4];2048],1.);
        assert_eq!(pixels.iter().filter(|p|p[1]>0.).count(),1);
        assert_eq!(pixels[20100][1],1.);
    }
}

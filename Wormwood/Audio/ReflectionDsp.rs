//! Feed-forward renderer for validated material reflections. Only the source
//! enters delay history. Never recirculate echoes or synthesize a room tail.
//! Construction allocates. The sample and reset paths do not.
use super::{V, air, dot, reflections::{Tap, MAX_TAPS}};

const MAX_DELAY: f32 = 2.6;
#[derive(Clone, Copy, Debug)]
pub(crate) struct Route {
    pub active: bool,
    pub cabinet: bool,
    pub gain: f32,
    pub count: usize,
    pub taps: [Tap; MAX_TAPS],
}
impl Default for Route {
    fn default() -> Self {
        Self { active: false, cabinet: false, gain: 0., count: 0, taps: [Tap::default(); MAX_TAPS] }
    }
}
pub(crate) fn valid(route: &Route) -> bool {
    route.count <= MAX_TAPS && route.gain.is_finite() && (0. ..=16.).contains(&route.gain)
        && route.taps[..route.count].iter().all(|t|
            t.delay_seconds.is_finite() && (0. ..=MAX_DELAY).contains(&t.delay_seconds)
            && t.direction.iter().all(|v|v.is_finite())
            && t.bands.iter().all(|v|v.is_finite() && (0. ..=4.).contains(v)))
}
#[derive(Clone, Copy, Default)]
struct Arrival {
    delay: f32,
    previous: f32,
    fade: f32,
    bands: [f32; 3],
    direction: V,
    initialized: bool,
    left: f32,
    right: f32,
}
struct Bus {
    history: Box<[[f32;3]]>,
    write: usize,
    filled: usize,
    low: f32,
    upper: f32,
    gain: f32,
    active: bool,
    arrivals: [Arrival;MAX_TAPS],
    air: [air::Filter;MAX_TAPS],
}
impl Bus {
    fn new(rate:f32)->Self {
        Self {history:vec![[0.;3];(rate*MAX_DELAY).ceil() as usize+2].into_boxed_slice(),write:0,filled:0,
            low:0.,upper:0.,gain:0.,active:false,arrivals:[Arrival::default();MAX_TAPS],air:[air::Filter::default();MAX_TAPS]}
    }
    fn reset(&mut self) {
        self.write=0;self.filled=0;self.low=0.;self.upper=0.;self.gain=0.;self.active=false;
        self.arrivals=[Arrival::default();MAX_TAPS];
        self.air.fill(air::Filter::default());
    }
    fn sample(&self,delay:f32)->[f32;3] {
        if !delay.is_finite() || delay < 0. || delay >= (self.history.len()-1) as f32 {return [0.;3];}
        let whole=delay.floor() as usize;
        let fraction=delay-whole as f32;
        if whole>=self.filled{return [0.;3];}
        let len=self.history.len();let a=if self.write>=whole {self.write-whole}else{self.write+len-whole};
        let first=self.history[a];
        if fraction==0. {return first;}
        let second=if whole+1<self.filled {self.history[if a>0 {a-1}else{len-1}]}else{[0.;3]};
        std::array::from_fn(|i|first[i]+(second[i]-first[i])*fraction)
    }
}
#[inline]
fn clean(value:f32)->f32 {if value.is_finite() && value.abs()>=1e-20 {value.clamp(-1e6,1e6)}else{0.}}
#[inline]
fn smooth(current:f32,target:f32,speed:f32)->f32 {
    let delta=target-current;
    if delta.abs()<1e-5 {target}else{clean(current+delta*speed)}
}
#[inline]
fn band_sum(sample:[f32;3],gain:[f32;3])->f32 {sample[0]*gain[0]+sample[1]*gain[1]+sample[2]*gain[2]}
pub(crate) struct Mixer {
    buses:Vec<Bus>,
    rate:f32,
    low_alpha:f32,
    upper_alpha:f32,
    smooth:f32,
    fade_step:f32,
    last_right: V,
    air_bank: air::Bank,
}
impl Mixer {
    pub fn new(rate:u32,buses:usize)->Result<Self,String> {
        if !(8000..=192000).contains(&rate) || buses==0 || buses>32 {return Err("invalid reflection mixer dimensions".into());}
        let rate=rate as f32;
        Ok(Self {air_bank:air::Bank::new(rate),buses:(0..buses).map(|_|Bus::new(rate)).collect(),rate,
            low_alpha:1.-(-std::f32::consts::TAU*120./rate).exp(),
            upper_alpha:1.-(-std::f32::consts::TAU*1800./rate).exp(),
            smooth:1.-(-1./(0.01*rate)).exp(),fade_step:1./(0.02*rate),last_right:[f64::NAN;3]})
    }
    /// Invalidate the source history in bounded time without clearing the sample buffers.
    pub fn reset(&mut self) {for bus in &mut self.buses {bus.reset();}}
    pub fn frame(&mut self,input:&[f32],routes:&[Route],right:V,mono:bool)->[f32;2] {
        let mut out=[0.;2];
        let rotated=right!=self.last_right;self.last_right=right;
        for (index,bus) in self.buses.iter_mut().enumerate() {
            let Some(route)=routes.get(index).filter(|r|r.active) else {if bus.active {bus.reset();}continue;};
            // Bad external snapshots must never poison delay/filter history.
            if !route.gain.is_finite() || route.count>MAX_TAPS {if bus.active {bus.reset();}continue;}
            bus.active=true;
            let source=clean(input.get(index).copied().unwrap_or(0.));
            bus.low=clean(bus.low+self.low_alpha*(source-bus.low));
            bus.upper=clean(bus.upper+self.upper_alpha*(source-bus.upper));
            let bands=[bus.low,bus.upper-bus.low,source-bus.upper];
            bus.history[bus.write]=bands;
            bus.filled=bus.filled.saturating_add(1).min(bus.history.len());
            bus.gain=smooth(bus.gain,route.gain.clamp(0.,16.),self.smooth);
            let mut sound=[0.;2];
            for i in 0..MAX_TAPS {
                let target=route.taps[i];
                let enabled=i<route.count && target.delay_seconds.is_finite() && (0. ..=MAX_DELAY).contains(&target.delay_seconds);
                let current=&mut bus.arrivals[i];
                if !enabled && !current.initialized {continue;}
                if enabled && !current.initialized {
                    bus.air[i] = air::Filter::default();
                    current.delay=target.delay_seconds*self.rate;current.previous=current.delay;current.fade=1.;
                    current.direction=target.direction;current.initialized=true;
                    let pan=dot(current.direction,right).clamp(-1.,1.) as f32;
                    current.left=(0.5*(1.-pan)).sqrt();current.right=(0.5*(1.+pan)).sqrt();
                }
                if enabled && current.fade>=1. && (current.delay-target.delay_seconds*self.rate).abs()>=0.25 {
                    current.previous=current.delay;current.delay=target.delay_seconds*self.rate;current.fade=0.;
                }
                for band in 0..3 {
                    let gain=if enabled && target.bands[band].is_finite(){target.bands[band].clamp(0.,4.)}else{0.};
                    current.bands[band]=smooth(current.bands[band],gain,self.smooth);
                }
                let moving=enabled && current.direction!=target.direction;
                if moving {for axis in 0..3 {if target.direction[axis].is_finite(){
                    let d=target.direction[axis]-current.direction[axis];
                    current.direction[axis]=if d.abs()<1e-5 {target.direction[axis]}else{current.direction[axis]+d*self.smooth as f64};
                }}}
                if moving||rotated {
                    let pan=dot(current.direction,right).clamp(-1.,1.) as f32;
                    current.left=(0.5*(1.-pan)).sqrt();current.right=(0.5*(1.+pan)).sqrt();
                }
                current.fade=(current.fade+self.fade_step).min(1.);
                let arrival=*current;
                if arrival.bands.iter().all(|v|*v==0.){continue;}
                let mut value=band_sum(bus.sample(arrival.delay),arrival.bands);
                let mut frames = arrival.delay;
                if arrival.fade < 1. {
                    let old = band_sum(bus.sample(arrival.previous), arrival.bands);
                    value = old + (value - old) * arrival.fade;
                    frames = arrival.previous + (arrival.delay - arrival.previous) * arrival.fade;
                }
                if route.cabinet {
                    // A tap's delay includes every leg, even for a second bounce.
                    // These buses carry the original source PCM, never filtered dry audio.
                    value = bus.air[i].apply(&self.air_bank, frames * (343.0/self.rate), value);
                }
                if mono {sound[0]+=value*0.5;sound[1]+=value*0.5;}else{
                    sound[0]+=value*arrival.left;sound[1]+=value*arrival.right;
                }
            }
            // A zero route gain is an exact mute; state still advances so a
            // later unmute cannot replay a paused echo history.
            if route.gain>0. {out[0]+=sound[0]*bus.gain;out[1]+=sound[1]*bus.gain;}
            bus.write+=1;if bus.write==bus.history.len(){bus.write=0;}
        }
        out.map(clean)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn route(delay:f32)->Route {
        let mut r=Route {active:true,gain:1.,count:1,..Route::default()};
        r.taps[0]=Tap {delay_seconds:delay,direction:[1.,0.,0.],bands:[1.;3],..Tap::default()};r
    }
    #[test] fn disabled_and_muted_routes_add_exactly_zero() {
        let mut m=Mixer::new(8000,1).unwrap();
        for _ in 0..1000 {assert_eq!(m.frame(&[1.],&[Route::default()],[1.,0.,0.],false),[0.;2]);}
        let mut r=route(0.01);r.gain=0.;
        for _ in 0..1000 {assert_eq!(m.frame(&[1.],&[r],[1.,0.,0.],false),[0.;2]);}
    }
    #[test] fn reflected_impulse_has_geometric_onset_and_arrival_pan() {
        let mut m=Mixer::new(8000,1).unwrap();let r=route(0.01);
        for i in 0..100 {
            let out=m.frame(&[if i==0{1.}else{0.}],&[r],[1.,0.,0.],false);
            assert_eq!(out[0],0.);
            if i<80 {assert_eq!(out[1],0.);}else if i==80 {assert!(out[1]>0.1,"{out:?}");}
        }
    }
    #[test] fn fractional_delay_splits_impulse_over_adjacent_samples() {
        let mut m=Mixer::new(8000,1).unwrap();let r=route(80.5/8000.);
        let mut output=[0.;83];
        for (i,v) in output.iter_mut().enumerate(){*v=m.frame(&[if i==0{1.}else{0.}],&[r],[1.,0.,0.],true)[0]*2.;}
        assert!(output[..80].iter().all(|v|*v==0.));assert!(output[80]>0.1&&output[81]>0.1);assert!(output[82].abs()<1e-5);
    }
    #[test] fn mono_is_centered_and_reset_discards_old_arrivals() {
        let mut m=Mixer::new(8000,1).unwrap();let r=route(0.02);
        for i in 0..100 {let out=m.frame(&[if i==0{1.}else{0.}],&[r],[1.,0.,0.],true);assert_eq!(out[0],out[1]);}
        m.reset();
        for _ in 0..600 {assert_eq!(m.frame(&[0.],&[r],[1.,0.,0.],true),[0.;2]);}
        m.frame(&[1.],&[r],[1.,0.,0.],false);
        m.frame(&[0.],&[Route::default()],[1.,0.,0.],false);
        for _ in 0..600 {assert_eq!(m.frame(&[0.],&[r],[1.,0.,0.],false),[0.;2]);}
    }
    /// Isolated DSP throughput evidence, not native-device or whole-game latency.
    #[test]
    #[ignore = "manual optimized throughput measurement"]
    fn reflection_callback_throughput() {
        use std::{hint::black_box,time::Instant};
        let rate=48000;
        let mut environment=Mixer::new(rate,17).unwrap();
        let mut theatre=Mixer::new(rate,6).unwrap();
        let mut r=route(0.12);r.count=MAX_TAPS;
        for i in 0..MAX_TAPS {r.taps[i]=Tap {delay_seconds:0.01+i as f32*0.004,direction:[0.3,0.2,0.1],bands:[0.05;3],..Tap::default()};}
        let env=[r;17];let mut rig=[r;6];
        for route in &mut rig[..4] { route.cabinet = true; }
        let start=Instant::now();
        for _ in 0..rate {
            black_box(environment.frame(black_box(&[0.01;17]),black_box(&env),[1.,0.,0.],false));
            black_box(theatre.frame(black_box(&[0.01;6]),black_box(&rig),[1.,0.,0.],false));
        }
        eprintln!("23 active wet buses, 24 taps each, 1.0 s at {rate} Hz: {:?}",start.elapsed());
    }
}

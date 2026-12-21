//! Song-position automation for tape-style speed and pitch. BPM stays untouched.
use super::{document::State, render_clock::Clock, track_io::CcLane};

// Existing sessions keep their curves but cannot change transport speed.
pub(crate) const ENABLED: bool = false;

/// Logarithmic scale: bottom 0.25x, centre 1x, top 4x.
/// Gaps are neutral. Document order resolves overlapping transport curves.
pub(super) fn rates(state:&State,clock:&Clock,rate:u32)->Vec<f64>{
    if !ENABLED {return Vec::new();}
    let tracks:Vec<_>=state.track_order.iter().map(|id|&state.tracks[id])
        .filter(|t|t.cc_lane==CcLane::Varispeed)
        .map(|track|(track.cc_mod,state.clip_order.iter().map(|id|&state.clips[id]).filter(|c|c.track==track.id).collect::<Vec<_>>())).collect();
    if tracks.is_empty(){return Vec::new();}
    (0..clock.frames).map(|i|{
        let seconds=clock.at(i) as f64/rate as f64;
        for (modulation,clips) in &tracks {
            for clip in clips {
                if let Some(value)=super::cc_automation::normalized_value(&clip.content,seconds-clip.start,*modulation){
                    return 2_f64.powf(4.*value-2.);
                }
            }
        }
        1.
    }).collect()
}

/// Worker-side streaming equivalent of the callback's fractional reader.
/// One source frame of lookahead is retained across export blocks.
#[derive(Default)]
pub(super) struct Stream { previous:Option<([f32;4],f64)>,phase:f64 }
impl Stream {
    pub fn push(&mut self,frames:&[[f32;4]],rates:&[f64])->Vec<[f32;4]>{
        let mut output=Vec::new();
        for (i,&next) in frames.iter().enumerate(){
            let speed=rates.get(i).copied().unwrap_or(1.);
            if let Some((previous,previous_speed))=self.previous {
                while self.phase<1. {
                    let t=self.phase as f32;
                    output.push(std::array::from_fn(|ch|previous[ch]+(next[ch]-previous[ch])*t));
                    self.phase+=previous_speed+(speed-previous_speed)*self.phase;
                }
                self.phase-=1.;
            }
            self.previous=Some((next,speed));
        }
        output
    }
    pub fn finish(&mut self)->Vec<[f32;4]>{
        let mut output=Vec::new();
        if let Some((last,speed))=self.previous.take(){while self.phase<1.{output.push(last);self.phase+=speed;}}
        output
    }
}

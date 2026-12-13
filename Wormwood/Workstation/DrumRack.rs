//! Sixteen monophonic sample pads, four sixteen-step pattern pages, root MIDI
//! 48 and half-step gates. Audition preparation stays on the control/producer side.
use super::{
    document::{Clip, Content, Note, State, Track},
    playback::Source,
};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
#[derive(Clone, Default)]
struct History {
    next: Option<(u64, u64, u32)>,
    voices: Vec<Option<(u64, f64, u8)>>,
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Channel {
    #[serde(default="default_tempo")]
    pub bpm:f64,
    #[serde(default="default_pitches")]
    pub pitches:[u8;16],
    pub track: String,
    pub name: String,
    pub source: Option<String>,
    #[serde(default)]
    pub sample_start: f64,
    #[serde(default)]
    pub sample_end: Option<f64>,
    pub steps: u16,
    #[serde(default)]
    pub patterns: [u16; 4],
    #[serde(default)]
    pub color: usize,
    pub muted: bool,
    pub volume: f32,
}
fn default_tempo()->f64{120.}
fn default_pitches()->[u8;16]{[48;16]}
#[derive(Clone)]
pub(super) struct Rack {
    pub channels: Vec<Channel>,
    pub bpm: f64,
    pub preview: bool,
    pub page: usize,
    origin: Cell<Option<u64>>,
    preview_step: Cell<i32>,
    history: RefCell<History>,
    pub instances: std::collections::BTreeMap<String, usize>,
    pub instance_pages: std::collections::BTreeMap<String, usize>,
    pending: RefCell<[Option<(f64,u8)>; 16]>,
    auditions: RefCell<[Option<(u64, f64, u32,u8)>; 16]>,
}
impl Default for Rack {
    fn default() -> Self {
        Self {
            channels: Vec::new(),
            bpm: 120.,
            preview: false,
            page: 0,
            origin: Cell::new(None),
            preview_step: Cell::new(-1),
            history: RefCell::new(History::default()),
            instances: Default::default(),
            instance_pages: Default::default(),
            pending: RefCell::new([None; 16]),
            auditions: RefCell::new([None; 16]),
        }
    }
}
impl Rack {
    pub fn unlink(&mut self,id:&str) {
        self.instances.remove(id);
        self.instance_pages.remove(id);
    }
    pub fn reconcile_instances(&mut self,clips:&std::collections::BTreeMap<String,Clip>,frozen:&std::collections::BTreeMap<String,super::track_freeze::Frozen>) {
        // Manual MIDI edits (including a punch retaining the same clip identity)
        // detach the clip. Moving it along the same track keeps its pattern link.
        // Frozen originals retain their links while their rendered PCM is live.
        let channels=&self.channels;let pages=&self.instance_pages;
        self.instances.retain(|id,index| {
            let Some(channel)=channels.get(*index) else{return false};
            let page=pages.get(id).copied().unwrap_or(0);
            let Some(steps)=channel.patterns.get(page).copied() else{return false};
            let valid=|clip:&Clip|clip.track==channel.track&&matches!(clip.content,Content::Midi{..});
            clips.get(id).is_some_and(valid)
                || frozen.get(&channel.track).is_some_and(|entry|entry.originals.iter().any(|clip|clip.id==*id&&valid(clip)))
        });
        self.instance_pages.retain(|id,_|self.instances.contains_key(id));
        for (id,index) in &self.instances {
            if let Some(Clip{content:Content::Midi{notes,..},..})=clips.get(id){
                let c=&mut self.channels[*index];let page=self.instance_pages.get(id).copied().unwrap_or(0);
                let mask=(0..16).filter(|i|notes.iter().any(|n|(n.quarter-*i as f64/4.).abs()<1e-8&&n.pitch==c.pitches[*i]&&n.velocity>0.)).fold(0u16,|m,i|m|(1<<i));
                c.patterns[page]=mask;if page==self.page{c.steps=mask;}
            }
        }
    }
    pub fn remove_track(&mut self,id:&str,removed:&std::collections::BTreeSet<String>){
        self.instances.retain(|key,index|!removed.contains(key)&&self.channels.get(*index).is_some_and(|c|c.track!=id));
        // Pad positions are stable: deleting a MIDI lane disconnects its pad
        // rather than moving all later samples onto different physical pads.
        for c in &mut self.channels{if c.track==id{c.source=None;c.steps=0;c.patterns=[0;4];}}
        self.instance_pages.retain(|key,_|self.instances.contains_key(key));
        *self.pending.borrow_mut()=[None;16];
        *self.auditions.borrow_mut()=[None;16];
    }

    pub fn frozen(&self) -> Self {
        let mut r = self.clone();
        r.preview = false;
        r.origin.set(None);
        r.preview_step.set(-1);
        *r.history.borrow_mut() = History::default();
        *r.pending.borrow_mut() = [None;16];
        *r.auditions.borrow_mut() = [None;16];
        r
    }
    pub fn snapshot(&self, sources:&std::collections::BTreeMap<String,Source>) -> Value {
        json!({"bpm":self.bpm,"page":self.page,"preview":self.preview,"preview_step":self.preview_step.get(),"channels":self.channels.iter().map(|c|json!({"track":c.track,"name":c.name,"source":c.source,"steps":c.steps,"patterns":c.patterns,"color":c.color,"mute":c.muted,"volume":c.volume,"bpm":c.bpm,"pitches":c.pitches,"sample_start":c.sample_start,"sample_end":c.sample_end,"sample_rate":c.source.as_ref().and_then(|id|sources.get(id)).map(|source|source.sample_rate),"sample_duration":c.source.as_ref().and_then(|id|sources.get(id)).map(|source|source.samples.len() as f64/source.channels as f64/source.sample_rate as f64)})).collect::<Vec<_>>(),"instances":self.instances,"instance_pages":self.instance_pages})
    }
    pub fn channel(&self, track: &str) -> Option<&Channel> {
        self.channels.iter().find(|c| c.track == track)
    }
}
fn text(v: &Value, k: &str) -> Result<String, String> {
    v[k].as_str()
        .filter(|s| !s.is_empty() && s.len() <= 128)
        .map(str::to_owned)
        .ok_or_else(|| format!("{k} needs 1..128 bytes"))
}
fn number(v: &Value, k: &str, lo: f64, hi: f64) -> Result<f64, String> {
    v[k].as_f64()
        .filter(|x| x.is_finite() && *x >= lo && *x <= hi)
        .ok_or_else(|| format!("invalid {k}"))
}
fn pattern(steps: u16, bpm: f64) -> Content {
    Content::Midi { edo:12,scale:0,root:0,
        bpm,
        quarters: 4.,
        numerator: 4,
        denominator: 4,
        notes: (0..16)
            .filter(|i| steps & (1 << i) != 0)
            .map(|i| Note { bend:0.,tuning_cents:0.,
                id: format!("step-{i}"),
                quarter: i as f64 / 4.,
                length: 0.125,
                pitch: 48,
                velocity: 1.,
            })
            .collect(),
    }
}
fn matches_pattern(content:&Content,steps:u16,bpm:f64)->bool {
    let Content::Midi{edo,scale,root,bpm:actual_bpm,quarters,numerator,denominator,notes}=content else{return false};
    *edo==12&&*scale==0&&*root==0&&*actual_bpm==bpm&&*quarters==4.&&*numerator==4&&*denominator==4
        && notes.len()==steps.count_ones()as usize
        && notes.iter().zip((0..16).filter(|step|steps&(1<<step)!=0)).all(|(note,step)|
            note.id==format!("step-{step}")&&note.quarter==step as f64/4.&&note.length==0.125
            &&note.pitch==48&&note.velocity==1.&&note.bend==0.&&note.tuning_cents==0.)
}
fn capacity(s: &State, channel: usize, page: usize, steps: u16, extra: bool) -> Result<(), String> {
    let mut count = 0;
    for clip in s.clips.values() {
        if s.drum_rack.instances.get(&clip.id) == Some(&channel)
            && s.drum_rack.instance_pages.get(&clip.id).copied().unwrap_or(0)==page {
            count += steps.count_ones() as usize;
        } else if let Content::Midi { notes, .. } = &clip.content {
            count += notes.len();
        }
    }
    if extra {
        count += steps.count_ones() as usize;
    }
    if count > 8192 {
        return Err("document note capacity reached".into());
    }
    Ok(())
}
pub(super) fn command(s: &mut State, v: &Value) -> Result<(), String> {
    match v["action"].as_str().ok_or("rack action required")? {
        "add" => {
            if s.drum_rack.channels.len() >= 16 {
                return Err("rack or track capacity reached".into());
            }
            let id = text(v, "track")?;
            let name = text(v, "name")?;
            if s.tracks.contains_key(&id)||s.drum_rack.channels.iter().any(|c|c.track==id) {
                return Err("rack needs a new MIDI track identity".into());
            }
            let source = if v["source"].is_null() {
                None
            } else {
                let id = text(v, "source")?;
                if !s.sources.contains_key(&id) {
                    return Err("missing rack source".into());
                }
                Some(id)
            };
            let volume = [0.82, 0.62, 0.62, 0.48].get(s.drum_rack.channels.len()).copied().unwrap_or(0.62);
            let color=s.drum_rack.channels.len()%8;
            s.drum_rack.channels.push(Channel {
                bpm:120.,pitches:[48;16],sample_start:0.,sample_end:None,
                track: id,
                name,
                source,
                steps: 0,
                patterns: [0;4],
                color,
                muted: false,
                volume,
            });
            let c=s.drum_rack.channels.last().unwrap();
            if c.source.is_some(){let t=pad_voice_track(c);s.track_order.push(t.id.clone());s.tracks.insert(t.id.clone(),t);}
        }
        "preview" => {
            let enabled = v["enabled"]
                .as_bool()
                .ok_or("preview enabled must be boolean")?;
            s.drum_rack.preview = enabled;
            s.drum_rack.preview_step.set(-1);
            s.drum_rack.origin.set(None);
        }
        "page" => {
            let page=v["page"].as_u64().filter(|p|*p<4).ok_or("pattern page must be 0..3")? as usize;
            s.drum_rack.page=page;
            for channel in &mut s.drum_rack.channels {channel.steps=channel.patterns[page];}
        }
        "tempo" => {
            let bpm = number(v, "bpm", 1., 1000.)?;
            for (id, channel) in &s.drum_rack.instances {
                if let Some(clip) = s.clips.get(id) {
                    if clip.start + 240. / bpm > 86400. {
                        return Err("rack pattern exceeds timeline limit".into());
                    }
                    let page=s.drum_rack.instance_pages.get(id).copied().unwrap_or(0);
                    capacity(s, *channel, page, s.drum_rack.channels[*channel].patterns[page], false)?;
                }
            }
            s.drum_rack.bpm = bpm;
            s.drum_rack.origin.set(None);
            for (id, ch) in &s.drum_rack.instances {
                if let Some(clip) = s.clips.get_mut(id) {
                    let page=s.drum_rack.instance_pages.get(id).copied().unwrap_or(0);
                    clip.content = pattern(s.drum_rack.channels[*ch].patterns[page], bpm);
                }
            }
        }
        action => {
            let index = v["channel"]
                .as_u64()
                .filter(|i| *i < s.drum_rack.channels.len() as u64)
                .ok_or("invalid rack channel")? as usize;
            let mut c = s.drum_rack.channels[index].clone();
            match action {
                "connect"=>{c.source=None;},
                "steps" => {
                    c.steps = v["steps"]
                        .as_u64()
                        .filter(|x| *x <= 65535)
                        .ok_or("steps must be a 16-bit mask")? as u16;
                    capacity(s, index, s.drum_rack.page, c.steps, false)?;
                    c.patterns[s.drum_rack.page]=c.steps;
                }
                "channel_tempo"=>{
                    c.bpm=number(v,"bpm",1.,1000.)?;
                    for (id,ch) in &s.drum_rack.instances{if *ch==index{if let Some(Clip{content:Content::Midi{bpm,..},..})=s.clips.get_mut(id){*bpm=c.bpm;}}}
                }
                "pitch"=>{
                    let step=v["step"].as_u64().filter(|i|*i<16).ok_or("invalid step")? as usize;
                    let pitch=v["pitch"].as_u64().filter(|i|*i<128).ok_or("invalid pitch")? as u8;
                    let old=c.pitches[step];
                    for(id,ch)in &s.drum_rack.instances{if *ch==index{if let Some(Clip{content:Content::Midi{notes,..},..})=s.clips.get_mut(id){
                        let quarter=step as f64/4.;let enabled=notes.iter().any(|n|(n.quarter-quarter).abs()<1e-8&&n.pitch==old);
                        notes.retain(|n|!((n.quarter-quarter).abs()<1e-8&&(n.pitch==old||n.pitch==pitch)));
                        if enabled{notes.push(Note{id:format!("step-{step}"),quarter,length:0.25,pitch,velocity:1.,bend:0.,tuning_cents:0.});}
                    }}}
                    c.pitches[step]=pitch;
                }
                "sample_range" => {
                    if v.get("expected_track").is_some() && v["expected_track"]!=c.track{return Err("pad changed during sample edit".into());}
                    if v.get("expected_source").is_some() && v["expected_source"].as_str()!=c.source.as_deref(){return Err("pad sample was replaced during edit".into());}
                    let source=c.source.as_ref().and_then(|id|s.sources.get(id)).ok_or("Load a sample into this pad first")?;
                    let duration=source.samples.len() as f64/source.channels as f64/source.sample_rate as f64;
                    let start=number(v,"start_seconds",0.,duration)?;
                    let end=number(v,"end_seconds",0.,duration)?;
                    if start>=end || (end*source.sample_rate as f64).round()<=(start*source.sample_rate as f64).round() {return Err("sample end must be at least one frame after start".into());}
                    c.sample_start=(start*source.sample_rate as f64).round()/source.sample_rate as f64;c.sample_end=Some((end*source.sample_rate as f64).round()/source.sample_rate as f64);
                }
                "stop_sample" => {
                    s.drum_rack.pending.borrow_mut()[index]=None;
                    s.drum_rack.auditions.borrow_mut()[index]=None;
                }
                "trigger" => {
                    let velocity=number(v,"velocity",0.,1.)?;
                    let source=c.source.as_ref().ok_or("Load a sample into this pad first")?;
                    if !s.sources.contains_key(source){return Err("missing rack source".into());}
                    // The UI only writes a bounded request. Render::prepare consumes
                    // it on the serialized audio producer, never the device callback.
                    s.drum_rack.pending.borrow_mut()[index]=Some((velocity,v["pitch"].as_u64().unwrap_or(48).min(127)as u8));
                }
                "color" => {c.color=v["color"].as_u64().filter(|i|*i<8).ok_or("pad color must be 0..7")? as usize;}
                "mix" => {
                    if let Some(value) = v.get("mute") {
                        c.muted = value.as_bool().ok_or("mute must be boolean")?;
                    }
                    if v.get("volume").is_some() {
                        c.volume = number(v, "volume", 0., 1.)? as f32;
                    }
                }
                "source" => {
                    let source = text(v, "source")?;
                    if !s.sources.contains_key(&source) {
                        return Err("missing rack source".into());
                    }
                    c.source = Some(source);
                    c.sample_start=0.;c.sample_end=None;
                    if v.get("name").is_some() {
                        c.name = text(v, "name")?;
                    }
                }
                "import" => {
                    let path = v["path"]
                        .as_str()
                        .filter(|p| !p.is_empty() && p.len() <= 4096)
                        .ok_or("sample path needs 1..4096 bytes")?
                        .to_owned();
                    let id = text(v, "source")?;
                    if s.sources.contains_key(&id) {
                        return Err(
                            "sample source identity already exists; bind it with source instead"
                                .into(),
                        );
                    }
                    let source = super::drum_sample::read_timeline(std::path::Path::new(&path))?;
                    let total = s
                        .sources
                        .iter()
                        .filter(|(key, _)| **key != id)
                        .map(|(_, source)| source.samples.len())
                        .sum::<usize>()
                        + source.samples.len();
                    if (!s.sources.contains_key(&id) && s.sources.len() >= 256) || total > super::drum_sample::MAX_TIMELINE_VALUES
                    {
                        return Err("decoded source capacity reached".into());
                    }
                    c.name = std::path::Path::new(&path)
                        .file_stem()
                        .and_then(|n| n.to_str())
                        .unwrap_or("Sample")
                        .chars()
                        .take(32)
                        .collect();
                    c.source = Some(id.clone());
                    c.sample_start=0.;c.sample_end=None;
                    s.sources.insert(id, source);
                }
                "place" => {
                    let id = text(v, "id")?;
                    let start = number(v, "start_seconds", 0., 86400.)?;
                    if s.clips.contains_key(&id) || s.clips.len() >= 512 {
                        return Err("pattern identity exists or clip capacity reached".into());
                    }
                    if start + 240. / s.drum_rack.bpm > 86400. {
                        return Err("pattern exceeds timeline limit".into());
                    }
                    capacity(s, index, s.drum_rack.page, c.steps, true)?;
                    let clip = Clip { window:None, mida_source:None, loop_range:None, output:String::new(),lane:0., gain:1., fade_in:0., fade_out:0.,
                        id: id.clone(),
                        track: c.track.clone(),
                        start,
                        content: pattern(c.steps, s.drum_rack.bpm),
                    };
                    // Legacy explicit pattern export creates its own lane; pad setup never does.
                    if !s.tracks.contains_key(&clip.track){let t=pad_voice_track(&c);s.track_order.push(t.id.clone());s.tracks.insert(t.id.clone(),t);}
                    s.clips.insert(id.clone(), clip);
                    s.clip_order.push(id.clone());
                    s.drum_rack.instances.insert(id, index);
                    s.drum_rack.instance_pages.insert(v["id"].as_str().unwrap().to_owned(),s.drum_rack.page);
                }
                _ => return Err("unknown rack action".into()),
            }
            if action == "steps" {
                for (id, ch) in &s.drum_rack.instances {
                    if *ch == index && s.drum_rack.instance_pages.get(id).copied().unwrap_or(0)==s.drum_rack.page {
                        if let Some(clip) = s.clips.get_mut(id) {
                            if let Content::Midi{notes,..}=&mut clip.content {
                                for step in 0..16{let quarter=step as f64/4.;let pitch=c.pitches[step];let on=c.steps&(1<<step)!=0;
                                    let exists=notes.iter().any(|n|(n.quarter-quarter).abs()<1e-8&&n.pitch==pitch);
                                    if !on{notes.retain(|n|!((n.quarter-quarter).abs()<1e-8&&n.pitch==pitch));}
                                    else if !exists{notes.push(Note{id:format!("step-{step}"),quarter,length:0.25,pitch,velocity:1.,bend:0.,tuning_cents:0.});}
                                }
                            }
                        }
                    }
                }
            }
            if matches!(action,"source"|"import"|"connect") && !s.tracks.contains_key(&c.track){
                let id=format!("{}-sequence",c.track);
                if !s.clips.contains_key(&id){capacity(s,index,s.drum_rack.page,c.steps,true)?;}
                let t=pad_voice_track(&c);s.track_order.push(t.id.clone());s.tracks.insert(t.id.clone(),t);
                if !s.clips.contains_key(&id){
                    s.clips.insert(id.clone(),Clip{window:None,mida_source:None,loop_range:None,output:String::new(),lane:0.,gain:1.,fade_in:0.,fade_out:0.,id:id.clone(),track:c.track.clone(),start:0.,content:{let mut content=pattern(c.steps,c.bpm);if let Content::Midi{notes,..}=&mut content{for note in notes{note.pitch=c.pitches[(note.quarter*4.).round()as usize];}}content}});
                    s.clip_order.push(id.clone());s.drum_rack.instances.insert(id.clone(),index);s.drum_rack.instance_pages.insert(id,s.drum_rack.page);
                }
            }
            if let Some(t) = s.tracks.get_mut(&c.track) {
                if matches!(action, "source" | "import") {
                    t.name = c.name.clone();
                }
            }
            s.drum_rack.channels[index] = c;
        }
    }
    Ok(())
}
struct Voice<'a> {
    track: usize,
    channel: &'a Channel,
    source: &'a Source,
    hits: Vec<(u64, f64, u8)>,
}
pub(super) struct Render<'a> {
    voices: Vec<Voice<'a>>,
    rate: u32,
    preview: Option<u64>,
    bpm: f64,
    loop_pcm: Vec<(usize, Vec<[f32; 2]>)>,
}
impl<'a> Render<'a> {
    pub fn prepare(
        s: &'a State,
        tracks: &[&Track],
        rate: u32,
        monitor: bool,
        capture: Option<u64>,
        clock: &super::render_clock::Clock,
    ) -> Result<Self, String> {
        let preview = if s.drum_rack.preview {
            let at = capture.unwrap_or(0);
            let origin = s.drum_rack.origin.get().unwrap_or(at);
            s.drum_rack.origin.set(Some(origin));
            Some(at.saturating_sub(origin))
        } else {
            None
        };
        s.drum_rack.preview_step.set(preview.map_or(-1, |elapsed| {
            let period = (240. / s.drum_rack.bpm * rate as f64).round().max(16.) as u64;
            ((elapsed % period) * 16 / period).min(15) as i32
        }));
        let mut voices = Vec::new();
        for (index, track) in tracks.iter().enumerate() {
            let Some(c) = s.drum_rack.channel(&track.id) else {
                continue;
            };
            let Some(id) = &c.source else { continue };
            let source = s.sources.get(id).ok_or("missing drum rack sample")?;
            let mut hits = Vec::new();
            if !monitor && preview.is_none() && !super::rhythm_performance::suppressed(&track.id) {
                for clip in s
                    .clip_order
                    .iter()
                    .map(|id| &s.clips[id])
                    .filter(|c| c.track == track.id)
                {
                    if matches!(clip.content,Content::Midi{..}){
                        let (lo,hi)=clock.bounds();let tail=source.samples.len()as f64/source.channels as f64/source.sample_rate as f64;
                        for (on,_,n) in clip.midi_events(lo as f64/rate as f64-tail,hi as f64/rate as f64)? {hits.push(((on*rate as f64).round()as u64,n.velocity,n.pitch));}
                    }
                }
            }
            hits.sort_by_key(|h| h.0);
            voices.push(Voice {
                track: index,
                channel: c,
                source,
                hits,
            });
        }
        let mut result = Self {
            voices,
            rate,
            preview,
            bpm: s.drum_rack.bpm,
            loop_pcm: Vec::new(),
        };
        // A contiguous producer sequence carries the one-shot through natural wraps.
        // Direct/offline ranges remain pure absolute-clock reconstruction.
        if let Some(sequence) = clock.sequence.filter(|_| preview.is_none() && !monitor) {
            let mut history = s.drum_rack.history.borrow_mut();
            let continuous = history.next == Some((sequence.generation, sequence.frame, rate));
            history.voices.resize(s.drum_rack.channels.len(), None);
            if !continuous {
                history.voices.fill(None);
            }
            for v in &result.voices {
                let ch = s
                    .drum_rack
                    .channels
                    .iter()
                    .position(|c| c.track == tracks[v.track].id)
                    .unwrap();
                let mut phase = history.voices[ch];
                let mut pcm = Vec::with_capacity(clock.frames);
                for i in 0..clock.frames {
                    let at = clock.at(i);
                    let pos = v.hits.partition_point(|h| h.0 <= at);
                    if let Some(hit) = pos.checked_sub(1).map(|j| v.hits[j]) {
                        if hit.0 == at || (!continuous && i == 0) {
                            phase = Some((at - hit.0, hit.1,hit.2));
                        }
                    }
                    pcm.push(phase.map_or([0.; 2], |(elapsed, velocity,pitch)| {
                        sample_region(
                            v.source, v.channel,
                            ((elapsed as f64)*2f64.powf((pitch as f64-48.)/12.)).round() as u64,
                            rate,
                            v.channel.volume,
                            velocity,
                            v.channel.muted,
                        )
                    }));
                    if let Some((age, velocity,pitch)) = phase {
                        phase = Some((age.saturating_add(1), velocity,pitch));
                    }
                }
                history.voices[ch] = phase;
                result.loop_pcm.push((v.track, pcm));
            }
            history.next = Some((
                sequence.generation,
                sequence.frame + clock.frames as u64,
                rate,
            ));
        } else {
            *s.drum_rack.history.borrow_mut() = History::default();
        }
        // Both event sources own the same audible voice. A manual hit replaces
        // the current pattern tail; the next pattern onset replaces that hit.
        if monitor || clock.sequence.is_some() {
            let at=capture.unwrap_or(clock.start);
            let mut pending=s.drum_rack.pending.borrow_mut();
            let mut auditions=s.drum_rack.auditions.borrow_mut();
            let mut blocks=Vec::new();
            for voice in &result.voices {
                let channel=s.drum_rack.channels.iter().position(|c|c.track==tracks[voice.track].id).unwrap();
                let clicked=pending[channel].take();
                if let Some((velocity,pitch))=clicked {auditions[channel]=Some((at,velocity,rate,pitch));}
                if auditions[channel].is_some_and(|(start,_,old_rate,_)|at<start||old_rate!=rate){auditions[channel]=None;}
                let mut pcm=Vec::with_capacity(clock.frames);
                for i in 0..clock.frames {
                    if !(i==0&&clicked.is_some()) && result.pattern_hit(voice,clock.at(i),i).is_some_and(|hit|hit.0==0) {
                        auditions[channel]=None;
                    }
                    let value=if let Some((start,velocity,_,pitch))=auditions[channel] {
                        sample_region(voice.source,voice.channel,((at-start+i as u64)as f64*2f64.powf((pitch as f64-48.)/12.)).round()as u64,rate,voice.channel.volume,velocity,voice.channel.muted)
                    }else{result.pattern_sample(voice.track,clock.at(i),i)};
                    pcm.push(value);
                }
                blocks.push((voice.track,pcm));
            }
            result.loop_pcm=blocks;
        }
        Ok(result)
    }
    pub fn sample(&self, track: usize, at: u64, offset: usize) -> [f32; 2] {
        self.pattern_sample(track,at,offset)
    }
    fn pattern_sample(&self, track: usize, at: u64, offset: usize) -> [f32; 2] {
        if let Some((_, pcm)) = self.loop_pcm.iter().find(|(index, _)| *index == track) {
            return pcm[offset];
        }
        let Some(v) = self.voices.iter().find(|v| v.track == track) else {
            return [0.; 2];
        };
        if v.channel.muted {
            return [0.; 2];
        }
        let hit=self.pattern_hit(v,at,offset);
        let Some((elapsed, velocity,pitch)) = hit else {
            return [0.; 2];
        };
        sample_region(
            v.source, v.channel,
            ((elapsed as f64)*2f64.powf((pitch as f64-48.)/12.)).round() as u64,
            self.rate,
            v.channel.volume,
            velocity,
            v.channel.muted,
        )
    }
    fn pattern_hit(&self,v:&Voice<'_>,at:u64,offset:usize)->Option<(u64,f64,u8)> {
        if let Some(start) = self.preview {
            let time = start + offset as u64;
            let period = (240. / v.channel.bpm * self.rate as f64).round().max(16.) as u64;
            let cycle = time / period;
            let local = time % period;
            let mut latest:Option<(u64,u8)> = None;
            for step in 0..16 {
                if v.channel.steps & (1 << step) == 0 {
                    continue;
                }
                let position = (step as f64 * period as f64 / 16.).round() as u64;
                let on = if position <= local {
                    Some(cycle * period + position)
                } else if cycle > 0 {
                    Some((cycle - 1) * period + position)
                } else {
                    None
                };
                if let Some(on) = on {
                    if latest.is_none_or(|x| on > x.0) {
                        latest = Some((on,v.channel.pitches[step]));
                    }
                }
            }
            latest.map(|(on,pitch)| (time - on, 1.,pitch))
        } else {
            let i = v.hits.partition_point(|h| h.0 <= at);
            i.checked_sub(1).map(|i| (at - v.hits[i].0, v.hits[i].1,v.hits[i].2))
        }
    }

}

fn sample_region(source:&Source,channel:&Channel,elapsed:u64,rate:u32,volume:f32,velocity:f64,muted:bool)->[f32;2] {
    let count=source.samples.len()/source.channels;
    let start=(channel.sample_start*source.sample_rate as f64).round().max(0.)as usize;
    let end=channel.sample_end.map(|end|(end*source.sample_rate as f64).round().max(0.)as usize).unwrap_or(count).min(count);
    let position=start as f64+elapsed as f64*source.sample_rate as f64/rate as f64;
    let frame=position.floor()as usize;
    if muted||start>=end||frame>=end{return [0.;2];}
    let next=(frame+1).min(end-1);let fraction=(position-frame as f64)as f32;
    std::array::from_fn(|ch|{let ch=ch.min(source.channels-1);let a=source.samples[frame*source.channels+ch];let b=source.samples[next*source.channels+ch];(a+(b-a)*fraction)*volume*velocity as f32})
}

#[cfg(test)]
fn sample_source(
    source: &Source,
    elapsed: u64,
    rate: u32,
    volume: f32,
    velocity: f64,
    muted: bool,
) -> [f32; 2] {
    if muted {
        return [0.; 2];
    }
    let position = elapsed as f64 * source.sample_rate as f64 / rate as f64;
    let frame = position.floor() as usize;
    let count = source.samples.len() / source.channels;
    if frame >= count {
        return [0.; 2];
    }
    let next = (frame + 1).min(count - 1);
    let fraction = (position - frame as f64) as f32;
    std::array::from_fn(|ch| {
        let ch = ch.min(source.channels - 1);
        let a = source.samples[frame * source.channels + ch];
        let b = source.samples[next * source.channels + ch];
        (a + (b - a) * fraction) * volume * velocity as f32
    })
}

#[cfg(test)]
mod drum_rack_tests {
    use super::super::{document::dispatch, playback};
    use super::*;
    fn edit(s: &mut State, mut v: Value) -> Result<Value, String> {
        v["document_revision"] = json!(s.revision);
        dispatch(s, "DrumRack", &v)
    }
    #[test]
    fn imports_full_song_and_keeps_tail_with_shared_document_budget() {
        use std::io::{Seek, SeekFrom, Write};
        let directory = std::env::temp_dir().join(format!("mirror-pad-song-{}", crate::platform_runtime::process_id()));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("Three minute song.wav");
        let frames = 48_000u32 * 180;
        let bytes = frames * 4;
        let mut file = std::fs::File::create(&path).unwrap();
        file.write_all(b"RIFF").unwrap();
        file.write_all(&(36 + bytes).to_le_bytes()).unwrap();
        file.write_all(b"WAVEfmt ").unwrap();
        file.write_all(&16u32.to_le_bytes()).unwrap();
        file.write_all(&1u16.to_le_bytes()).unwrap();
        file.write_all(&2u16.to_le_bytes()).unwrap();
        file.write_all(&48_000u32.to_le_bytes()).unwrap();
        file.write_all(&192_000u32.to_le_bytes()).unwrap();
        file.write_all(&4u16.to_le_bytes()).unwrap();
        file.write_all(&16u16.to_le_bytes()).unwrap();
        file.write_all(b"data").unwrap();
        file.write_all(&bytes.to_le_bytes()).unwrap();
        file.set_len(44 + bytes as u64).unwrap();
        file.seek(SeekFrom::End(-4)).unwrap();
        file.write_all(&16_384i16.to_le_bytes()).unwrap();
        file.write_all(&(-16_384i16).to_le_bytes()).unwrap();
        drop(file);
        let mut s = State::default();
        edit(&mut s, json!({"action":"add","track":"song-pad","name":"Song"})).unwrap();
        edit(&mut s, json!({"action":"steps","channel":0,"steps":1})).unwrap();
        edit(&mut s, json!({"action":"import","channel":0,"source":"song","path":path})).unwrap();
        let source = &s.sources["song"];
        assert_eq!(source.samples.len(), frames as usize * 2);
        assert_eq!(source.channels, 2);
        assert_eq!(sample_source(source, frames as u64 - 1, 48_000, 1., 1., false), [0.5, -0.5]);
        assert_eq!(s.drum_rack.channels[0].source.as_deref(), Some("song"));
        assert_eq!(s.drum_rack.channels[0].steps, 1);
        // Shared Arc storage keeps this boundary check small while exercising
        // the same per-source accounting used by ordinary document imports.
        let song = source.clone();
        s.sources.insert("other-song-a".into(), song.clone());
        s.sources.insert("other-song-b".into(), song);
        let revision = s.revision;
        let error = edit(&mut s, json!({"action":"import","channel":0,"source":"too-much","path":path})).unwrap_err();
        assert!(error.contains("capacity"), "{error}");
        assert_eq!(s.revision, revision);
        assert!(!s.sources.contains_key("too-much"));
        assert_eq!(s.drum_rack.channels[0].source.as_deref(), Some("song"));
        std::fs::remove_dir_all(directory).unwrap();
    }
    #[test]
    fn launcher_and_sequence_share_trimmed_monophonic_voice() {
        use super::super::render_clock::{Clock,Sequence};
        let mut s=fixture();
        edit(&mut s,json!({"action":"sample_range","channel":0,"start_seconds":0.000125,"end_seconds":0.000375})).unwrap();
        let render=|s:&State,start,frames,sequence,monitor| {
            let tracks=vec![&s.tracks["drum"]];
            let clock=Clock{start,frames,sequence:Some(Sequence{generation:1,frame:sequence}),loop_range:None};
            let rack=Render::prepare(s,&tracks,8000,monitor,Some(start),&clock).unwrap();
            (0..frames).map(|i|rack.sample(0,clock.at(i),i)).collect::<Vec<_>>()
        };
        let expected=render(&s,0,3,0,false);
        assert_eq!(expected[0],[0.75*0.82,0.25*0.82]);
        assert_eq!(expected[2],[0.;2]);
        edit(&mut s,json!({"action":"trigger","channel":0,"velocity":1.})).unwrap();
        let clicked=render(&s,100,3,100,true);
        assert_eq!(clicked,expected);
        let revision=s.revision;
        edit(&mut s,json!({"action":"trigger","channel":0,"velocity":1.})).unwrap();
        assert_eq!(render(&s,110,1,110,true)[0],expected[0]);
        edit(&mut s,json!({"action":"stop_sample","channel":0})).unwrap();
        assert_eq!(render(&s,111,1,111,true)[0],[0.;2]);
        assert_eq!(s.revision,revision);
        edit(&mut s,json!({"action":"trigger","channel":0,"velocity":1.})).unwrap();
        assert_eq!(render(&s,112,1,112,true)[0],expected[0]);
        // A sequence hit and click on the same frame produce exactly one hit.
        edit(&mut s,json!({"action":"trigger","channel":0,"velocity":1.})).unwrap();
        assert_eq!(render(&s,0,1,0,false)[0],expected[0]);
        edit(&mut s,json!({"action":"trigger","channel":0,"velocity":1.})).unwrap();
        assert_eq!(render(&s,1,1,1,false)[0],expected[0]);
        assert_eq!(render(&s,2,2,2,false),vec![expected[1],[0.;2]]);
        // The next programmed onset interrupts a still-running launcher hit.
        edit(&mut s,json!({"action":"trigger","channel":0,"velocity":0.5})).unwrap();
        let crossed=render(&s,999,2,999,false);
        assert_eq!(crossed[0],[expected[0][0]*0.5,expected[0][1]*0.5]);
        assert_eq!(crossed[1],expected[0]);
        let revision=s.revision;
        assert!(edit(&mut s,json!({"action":"sample_range","channel":0,"start_seconds":0.0004,"end_seconds":0.0001})).is_err());
        assert_eq!(s.revision,revision);
        let revision=s.revision;dispatch(&mut s,"Undo",&json!({"document_revision":revision})).unwrap();
        assert_eq!(s.drum_rack.channels[0].sample_start,0.);
        assert_eq!(s.drum_rack.channels[0].sample_end,None);
    }
    fn fixture() -> State {
        let mut s = State::default();
        dispatch(&mut s,"PutSource",&json!({"document_revision":0,"id":"kick","sample_rate":8000,"channels":2,"samples":[1.,0.5,0.75,0.25,0.5,0.125,0.25,0.0625]})).unwrap();
        edit(
            &mut s,
            json!({"action":"add","track":"drum","name":"Kick","source":"kick"}),
        )
        .unwrap();
        edit(&mut s, json!({"action":"steps","channel":0,"steps":3})).unwrap();
        edit(
            &mut s,
            json!({"action":"place","channel":0,"id":"pattern","start_seconds":0.}),
        )
        .unwrap();
        s
    }
    fn render(s: &State, start: u64, frames: u64) -> Value {
        playback::render(
            s,
            &json!({"sample_rate":8000,"start_frame":start,"frames":frames}),
        )
        .unwrap()
    }
    #[test]
    fn step_edits_preserve_unrelated_midi_and_follow_deletions(){
        let mut s=fixture();
        if let Content::Midi{notes,..}=&mut s.clips.get_mut("pattern").unwrap().content{
            notes.push(Note{id:"free-note".into(),quarter:0.03125,length:0.1,pitch:72,velocity:1.,bend:0.,tuning_cents:0.});
            notes.retain(|n|n.id!="step-0");
        }
        s.drum_rack.reconcile_instances(&s.clips,&s.freeze.frozen);
        assert_eq!(s.drum_rack.channels[0].steps,2);
        edit(&mut s,json!({"action":"steps","channel":0,"steps":6})).unwrap();
        let Content::Midi{notes,..}=&s.clips["pattern"].content else{panic!()};
        assert!(notes.iter().any(|n|n.id=="free-note"));
        assert!(s.drum_rack.instances.contains_key("pattern"));
    }
    fn live_render(s: &mut State, at: u64) -> Value {
        let revision=s.revision;
        dispatch(s,"CaptureInput",&json!({"document_revision":revision,"sample_rate":8000,"capture_start_frame":at,
            "timeline_start_frame":0,"frames":2,"playing":false,"recording":false,"live_inputs":{"physical":[]},"midi_events":[]})).unwrap();
        playback::render(s,&json!({"sample_rate":8000,"start_frame":0,"frames":2,"monitor_only":true,"capture_start_frame":at})).unwrap()
    }
    #[test]
    fn root_note_and_pattern_clock_match_cardinal() {
        let s = fixture();
        let Content::Midi {
            notes,
            bpm,
            quarters,
            ..
        } = &s.clips["pattern"].content
        else {
            panic!()
        };
        assert_eq!((*bpm, *quarters), (120., 4.));
        assert_eq!(
            (notes[0].pitch, notes[1].quarter, notes[1].length),
            (48, 0.25, 0.125)
        );
        assert_eq!(s.tracks["drum"].kind, "midi");
    }
    #[test]
    fn sampler_routes_stereo_to_shared_bus_without_sine_or_averaging() {
        let s = fixture();
        let v = render(&s, 0, 4);
        assert_eq!(v["audio_complete"], true);
        assert!((v["lsffr"][0][2].as_f64().unwrap() - 1.23).abs() < 1e-6);
        assert_eq!(v["lsffr"][0][0], 0.);
        assert_eq!(v["lsffr"][0][3], 0.);
    }
    #[test]
    fn split_ranges_and_seek_reconstruct_one_shot_tails() {
        let s = fixture();
        let whole = render(&s, 0, 8);
        let a = render(&s, 0, 2);
        let b = render(&s, 2, 6);
        let joined = a["lsffr"]
            .as_array()
            .unwrap()
            .iter()
            .chain(b["lsffr"].as_array().unwrap())
            .cloned()
            .collect::<Vec<_>>();
        assert_eq!(whole["lsffr"], json!(joined));
        assert_eq!(render(&s, 1000, 1)["lsffr"][0], whole["lsffr"][0]);
    }
    #[test]
    fn pattern_edits_sync_instances_and_preserve_positions() {
        let mut s = fixture();
        edit(
            &mut s,
            json!({"action":"place","channel":0,"id":"second","start_seconds":3.}),
        )
        .unwrap();
        edit(&mut s, json!({"action":"steps","channel":0,"steps":32768})).unwrap();
        for id in ["pattern", "second"] {
            let Content::Midi { notes, .. } = &s.clips[id].content else {
                panic!()
            };
            assert_eq!(notes.len(), 1);
            assert_eq!(notes[0].quarter, 3.75);
        }
        assert_eq!(s.clips["second"].start, 3.);
    }
    #[test]
    fn rejected_patch_and_stale_revision_are_atomic() {
        let mut s = fixture();
        let before = dispatch(&mut s, "Snapshot", &Value::Null).unwrap();
        assert!(
            edit(
                &mut s,
                json!({"action":"mix","channel":0,"mute":true,"volume":2.})
            )
            .is_err()
        );
        assert_eq!(dispatch(&mut s, "Snapshot", &Value::Null).unwrap(), before);
        assert!(
            dispatch(
                &mut s,
                "DrumRack",
                &json!({"document_revision":0,"action":"preview","enabled":true})
            )
            .is_err()
        );
    }
    #[test]
    fn rack_and_track_mute_both_silence_samples() {
        let mut s = fixture();
        edit(&mut s, json!({"action":"mix","channel":0,"mute":true})).unwrap();
        assert_eq!(render(&s, 0, 4)["lsffr"], json!(vec![[0.; 4]; 4]));
        edit(&mut s, json!({"action":"mix","channel":0,"mute":false})).unwrap();
        s.tracks.get_mut("drum").unwrap().mute = true;
        assert_eq!(render(&s, 0, 4)["lsffr"], json!(vec![[0.; 4]; 4]));
    }
    #[test]
    fn preview_uses_capture_clock_while_transport_is_stopped() {
        let mut s = fixture();
        edit(&mut s, json!({"action":"preview","enabled":true})).unwrap();
        let capture = |s: &mut State, at: u64| {
            let revision = s.revision;
            dispatch(s,"CaptureInput",&json!({"document_revision":revision,"sample_rate":8000,"capture_start_frame":at,"timeline_start_frame":0,"frames":2,"playing":false,"recording":false,"live_inputs":{"physical":[]},"midi_events":[]})).unwrap();
        };
        capture(&mut s, 0);
        let mut request = json!({"sample_rate":8000,"start_frame":0,"frames":2,"monitor_only":true,"capture_start_frame":0});
        let a = playback::render(&s, &request).unwrap();
        capture(&mut s, 2);
        request["capture_start_frame"] = json!(2);
        let b = playback::render(&s, &request).unwrap();
        let whole = render(&fixture(), 0, 4);
        assert_eq!(a["lsffr"][0], whole["lsffr"][0]);
        assert_eq!(b["lsffr"][0], whole["lsffr"][2]);
        assert_eq!(s.shared_snapshot().live["drum_rack"]["preview_step"], 0);
        assert!(!s.freeze_for_export().drum_rack.preview);
    }
    #[test]
    fn sample_rate_conversion_interpolates_without_changing_pitch() {
        let s = fixture();
        let v =
            playback::render(&s, &json!({"sample_rate":16000,"start_frame":0,"frames":2})).unwrap();
        let a = v["lsffr"][0][2].as_f64().unwrap();
        let b = v["lsffr"][1][2].as_f64().unwrap();
        assert!((a - 1.23).abs() < 1e-6);
        assert!((b - 1.025).abs() < 1e-6);
    }
    #[test]
    fn rack_capacity_does_not_add_an_orphan_track() {
        let mut s = State::default();
        for i in 0..16 {
            edit(
                &mut s,
                json!({"action":"add","track":format!("t{i}"),"name":"Row"}),
            )
            .unwrap();
        }
        let rev = s.revision;
        assert!(
            edit(
                &mut s,
                json!({"action":"add","track":"extra","name":"Extra"})
            )
            .is_err()
        );
        assert_eq!(s.tracks.len(), 0);
        assert_eq!(s.drum_rack.channels.len(),16);
        assert_eq!(s.revision, rev);
    }
    #[test]
    fn pattern_pages_preserve_links_and_undo_independently() {
        let mut s=fixture();
        edit(&mut s,json!({"action":"page","page":1})).unwrap();
        assert_eq!(s.drum_rack.channels[0].steps,0);
        edit(&mut s,json!({"action":"steps","channel":0,"steps":4})).unwrap();
        edit(&mut s,json!({"action":"place","channel":0,"id":"page-b","start_seconds":2.})).unwrap();
        edit(&mut s,json!({"action":"steps","channel":0,"steps":8})).unwrap();
        let note_quarters=|s:&State,id:&str|match &s.clips[id].content {Content::Midi{notes,..}=>notes.iter().map(|n|n.quarter).collect::<Vec<_>>(),_=>panic!()};
        assert_eq!(note_quarters(&s,"pattern"),[0.,0.25]);
        assert_eq!(note_quarters(&s,"page-b"),[0.75]);
        let revision=s.revision;
        dispatch(&mut s,"Undo",&json!({"document_revision":revision})).unwrap();
        assert_eq!(s.drum_rack.page,1);
        assert_eq!(s.drum_rack.channels[0].steps,4);
        assert_eq!(note_quarters(&s,"page-b"),[0.5]);
        edit(&mut s,json!({"action":"page","page":0})).unwrap();
        assert_eq!(s.drum_rack.channels[0].steps,3);
        edit(&mut s,json!({"action":"tempo","bpm":90.})).unwrap();
        assert_eq!(note_quarters(&s,"page-b"),[0.5]);
        assert_eq!(s.drum_rack.instance_pages["page-b"],1);
    }
    #[test]
    fn direct_pad_audition_is_live_stereo_and_outside_content_undo() {
        let mut s=fixture();
        let revision=s.revision;
        let before=dispatch(&mut s,"UndoStatus",&Value::Null).unwrap();
        edit(&mut s,json!({"action":"trigger","channel":0,"velocity":0.5})).unwrap();
        assert_eq!(s.revision,revision);
        assert_eq!(dispatch(&mut s,"UndoStatus",&Value::Null).unwrap(),before);
        let a=live_render(&mut s,100);
        let b=live_render(&mut s,102);
        let c=live_render(&mut s,104);
        assert!((a["lsffr"][0][2].as_f64().unwrap()-0.615).abs()<1e-6);
        assert!((b["lsffr"][0][2].as_f64().unwrap()-0.25625).abs()<1e-6);
        assert_eq!(c["lsffr"],json!(vec![[0.;4];2]));
        edit(&mut s,json!({"action":"trigger","channel":0,"velocity":1.})).unwrap();
        let mut export=s.freeze_for_export();
        assert_eq!(live_render(&mut export,106)["lsffr"],json!(vec![[0.;4];2]));
        assert!(live_render(&mut s,106)["lsffr"][0][2].as_f64().unwrap()>1.);
    }
    #[test]
    fn audition_preserves_frozen_tracks_and_rejects_bypassing_a_frozen_pad() {
        let mut s=fixture();
        edit(&mut s,json!({"action":"add","track":"frozen-pad","name":"Frozen","source":"kick"})).unwrap();
        edit(&mut s,json!({"action":"steps","channel":1,"steps":1})).unwrap();
        edit(&mut s,json!({"action":"place","channel":1,"id":"to-freeze","start_seconds":0.})).unwrap();
        let revision=s.revision;
        let job=dispatch(&mut s,"TrackFreezeBegin",&json!({"document_revision":revision,"id":"frozen-pad","sample_rate":8000})).unwrap();
        let request=json!({"job_id":job["job_id"]});
        let mut finished=false;
        for _ in 0..16 {let result=dispatch(&mut s,"TrackFreezeStep",&request).unwrap();if result["phase"]=="finished"{finished=true;break;}}
        assert!(finished);dispatch(&mut s,"TrackFreezeAccept",&request).unwrap();
        let revision=s.revision;
        edit(&mut s,json!({"action":"trigger","channel":0,"velocity":0.8})).unwrap();
        assert_eq!(s.revision,revision);
        assert!(edit(&mut s,json!({"action":"trigger","channel":1,"velocity":0.8})).unwrap_err().contains("frozen pad"));
        assert!(edit(&mut s,json!({"action":"steps","channel":0,"steps":7})).is_err());
        assert!(s.freeze.frozen("frozen-pad"));
        let rendered=live_render(&mut s,0);
        assert!(rendered["lsffr"][0][2].as_f64().unwrap()>0.);
    }
}

#[cfg(test)]
mod drum_rack_loop_tests {
    use super::super::{document::dispatch, playback};
    use super::*;
    #[test]
    fn contiguous_loop_wrap_carries_sample_tail_and_retrigger_restarts_it() {
        let mut s = State::default();
        let mut edit = |hook: &str, mut v: Value| {
            v["document_revision"] = json!(s.revision);
            dispatch(&mut s, hook, &v).unwrap();
        };
        edit(
            "PutSource",
            json!({"id":"hit","sample_rate":8000,"channels":1,"samples":[1.,0.75,0.5,0.25]}),
        );
        edit(
            "DrumRack",
            json!({"action":"add","track":"rack","name":"Hit","source":"hit"}),
        );
        edit(
            "PutClip",
            json!({"id":"note","track":"rack","kind":"midi","start_seconds":0.,"bpm":120.,"length_quarters":4.,"notes":[{"id":"n","quarter":0.0015,"length_quarters":0.1,"pitch":48,"velocity":1.}]}),
        );
        let render = |start, frames, seq| {
            playback::render(&s,&json!({"sample_rate":8000,"start_frame":start,"frames":frames,"playback_clock":{"generation":1,"sequence":seq},"loop_range":{"start_frame":4,"end_frame":8}})).unwrap()
        };
        let a = render(6, 2, 0);
        let b = render(4, 2, 2);
        let c = render(6, 1, 4);
        assert!(a["lsffr"][0][2].as_f64().unwrap() > 1.6);
        assert!((b["lsffr"][0][2].as_f64().unwrap() - 0.82).abs() < 1e-6);
        assert_eq!(a["lsffr"][0], c["lsffr"][0]);
    }
}

// Internal voice routing records never enter the document track collection.
pub(super) fn standalone_pcm(s:&State,rate:u32,monitor:bool,capture:Option<u64>,clock:&super::render_clock::Clock)->Result<Vec<[f32;2]>,String>{
 let virtual_tracks:Vec<Track>=s.drum_rack.channels.iter().filter(|c|!s.tracks.contains_key(&c.track)).map(|c|{
 let id=&c.track;let name=&c.name;
 pad_voice_track(c)
 }).collect();
 let refs:Vec<_>=virtual_tracks.iter().collect();
 if refs.is_empty(){return Ok(vec![[0.;2];clock.frames]);}
 let rack=Render::prepare(s,&refs,rate,monitor,capture,clock)?;
 Ok((0..clock.frames).map(|i|{let mut sum=[0.;2];for j in 0..refs.len(){let v=rack.sample(j,clock.at(i),i);sum[0]+=v[0];sum[1]+=v[1];}sum}).collect())
}

#[cfg(test)]mod groovebox_tests{
 use super::*;use super::super::{document::dispatch,playback};
 #[test]fn programming_before_loading_a_sound_preserves_steps_pitches_and_bank(){
  let mut s=State::default();
  for mut request in [json!({"action":"add","track":"blank-pad","name":"Blank"}),json!({"action":"page","page":2}),json!({"action":"steps","channel":0,"steps":129}),json!({"action":"pitch","channel":0,"step":7,"pitch":60})]{request["document_revision"]=json!(s.revision);dispatch(&mut s,"DrumRack",&request).unwrap();}
  assert!(s.tracks.is_empty());assert_eq!(s.drum_rack.channels[0].patterns[2],129);
  let revision=s.revision;dispatch(&mut s,"PutSource",&json!({"document_revision":revision,"id":"sample","sample_rate":8000,"channels":1,"samples":[0.5,0.25,0.,0.]})).unwrap();
  let revision=s.revision;dispatch(&mut s,"DrumRack",&json!({"document_revision":revision,"action":"source","channel":0,"source":"sample"})).unwrap();
  let clip=&s.clips["blank-pad-sequence"];assert_eq!(s.drum_rack.instance_pages[&clip.id],2);
  let Content::Midi{notes,..}=&clip.content else{panic!("Expected sequence MIDI")};assert_eq!(notes.len(),2);assert_eq!(notes[0].pitch,48);assert_eq!(notes[1].pitch,60);assert_eq!(notes[1].quarter,1.75);
 }
 #[test]fn sample_pads_save_and_play_through_midi_tracks(){
 let mut s=State::default();
 dispatch(&mut s,"PutSource",&json!({"document_revision":0,"id":"sample","sample_rate":8000,"channels":1,"samples":[0.5,0.25,0.,0.]})).unwrap();
 for request in [json!({"action":"add","track":"pad","name":"Kick","source":"sample"}),json!({"action":"steps","channel":0,"steps":1}),json!({"action":"preview","enabled":true})]{let mut request=request;request["document_revision"]=json!(s.revision);dispatch(&mut s,"DrumRack",&request).unwrap();}
 assert_eq!(s.tracks["pad"].kind,"midi");assert!(s.clips.is_empty());
 let revision=s.revision;dispatch(&mut s,"CaptureInput",&json!({"document_revision":revision,"sample_rate":8000,"capture_start_frame":0,"timeline_start_frame":0,"frames":4,"playing":false,"recording":false,"live_inputs":{"physical":[]},"midi_events":[]})).unwrap();
 let out=playback::render(&s,&json!({"sample_rate":8000,"start_frame":0,"frames":4,"monitor_only":true,"capture_start_frame":0})).unwrap();
 assert!(out["lsffr"].as_array().unwrap().iter().flat_map(|f|f.as_array().unwrap()).any(|v|v.as_f64().unwrap().abs()>0.),"{out}");
 let path=std::env::temp_dir().join(format!("mirror-groovebox-{}.wormwood",crate::platform_runtime::process_id()));
 let revision=s.revision;dispatch(&mut s,"ProjectSave",&json!({"document_revision":revision,"path":path})).unwrap();
 let mut reopened=State::default();dispatch(&mut reopened,"ProjectOpen",&json!({"document_revision":0,"path":path})).unwrap();
 assert_eq!(reopened.tracks["pad"].kind,"midi");assert_eq!(reopened.drum_rack.channels[0].source.as_deref(),Some("sample"));assert_eq!(reopened.drum_rack.channels[0].steps,1);
 let _=std::fs::remove_file(path);


 }
}

fn pad_voice_track(c:&Channel)->Track{let id=&c.track;let name=&c.name; Track {
                    mida:false,
            color: 0,
            output:String::new(),                    id: id.clone(),
                    name: name.clone(),
                    kind: "midi".into(),
                    gain: 1.,
                    mute: false,
                    solo: false,
                default_sound_muted: false,
                    route: Default::default(),
                    io: super::track_io::TrackIo::new("midi"),
                    gain_target: None,
                    cc_lane: Default::default(),
                    cc_device_slot: 0,
                    cc_parameter_slot: 0, cc_comp_parent: None, cc_comp_expanded: false, cc_mod: false,
                }
}

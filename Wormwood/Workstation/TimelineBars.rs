//! Independent zoom bar, clip overview and loop controls.
//! Control-side geometry and captured gestures. No audio work or allocation here.
use super::piano_roll::{Input, Rect};

pub(crate) const ZOOM_HEIGHT: f64 = 26.;
pub(crate) const OVERVIEW_HEIGHT:f64=26.;
pub(crate) const LOOP_HEIGHT: f64 = 13.;
pub(crate) const GAP: f64 = 10.;
pub(crate) const HEADER_HEIGHT: f64 = ZOOM_HEIGHT + OVERVIEW_HEIGHT + LOOP_HEIGHT + 2.*GAP + 14.;
pub(crate) const MIN_SECONDS: f64 = 0.00001;
pub(crate) const MAX_SECONDS: f64 = 3600.;
const DAY: f64 = 86400.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LoopRange {
    pub start: f64,
    pub end: f64,
    pub enabled: bool,
}
impl Default for LoopRange {
    fn default() -> Self {
        // DawTrackSystem.cpp:644–656, original free/multi-clock initialization.
        Self { start: 0., end: 10., enabled: false }
    }
}
#[derive(Clone, Copy, Debug)]
enum Drag {
    Zoom { last:[f64;2], initial_seconds:f64, dy:f64, direction:f64, anchor_fraction:f64, anchor_seconds:f64 },
    Overview { domain:[f64;2], mode:OverviewDrag },
    Move { origin_y: f64, offset: f64 },
    Start,
    End,
    Loop { offset: f64, length: f64 },
    Playhead { offset: f64 },
}
#[derive(Clone, Copy, Debug)]
enum OverviewDrag { Pan {offset:f64, span:f64, origin_y:f64, free:bool} }
#[derive(Clone, Copy, Debug)]
pub(crate) struct Geometry {
    pub zoom: Rect,
    pub overview:Rect,
    pub overview_window:Rect,
    pub overview_start:f64,
    pub overview_end:f64,
    pub loop_face: Rect,
    pub playhead: Option<Rect>,
    pub lane_left: f64,
    pub lane_width: f64,
}
#[derive(Default,Clone)]
pub(crate) struct Bars {
    pub offset_y: f64,
    pub rebase_quantum_seconds:f64,
    pub range: LoopRange,
    overview_range:Option<[f64;2]>,
    arrangement: bool,
    // Time visible before navigating, independent of both the document and
    // the current viewport. Owned by this editor, never saved into the song.
    overview_context: Option<[f64; 2]>,
    drag: Option<Drag>,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Rebase {
    pub shift:f64,
    pub seek:Option<f64>,
    pub range:LoopRange,
}
/// Cardinal DawLaneShortcutSystem.cpp computeRebaseShiftSamples, free/multi-
/// clock branch: whole sample-rate seconds, plus two quanta before rounding up.
pub(super) fn rebase_shift(negative:f64,rate:f64,seconds:f64)->f64 {
    let quantum=(rate*if seconds>0.{seconds}else{1.}).round().max(1.);
    ((-negative*rate+2.*quantum)/quantum).ceil()*quantum/rate
}
#[derive(Default, Debug)]
pub(crate) struct Update {
    pub consumed: bool,
    pub seek: Option<f64>,
    pub loop_changed: bool,
    pub rebase:Option<Rebase>,
    pub snap_unavailable:bool,
}
fn contains(r: Rect, p: [f64; 2]) -> bool {
    p[0] >= r.left && p[0] <= r.left + r.width && p[1] >= r.top && p[1] <= r.top + r.height
}
fn clamp_overview_start(start: f64, span: f64, [lo, hi]: [f64; 2]) -> f64 {
    // At full width, subtracting the span can round a fraction below lo.
    start.clamp(lo, (hi - span).max(lo))
}
impl Bars {
    pub fn rebased(&mut self,shift:f64,range:LoopRange){
        self.range=range;
        for domain in [&mut self.overview_range, &mut self.overview_context].into_iter().flatten() {
            domain[0] += shift;
            domain[1] += shift;
        }
        if let Some(Drag::Overview{domain,..})=&mut self.drag {
            domain[0]+=shift;domain[1]+=shift;
        }
    }
    /// Set the entire clip/project time extent, in seconds, before both layout
    /// and input. The visible interval is always included. During a captured
    /// gesture the domain stays fixed, even if edits change this input extent.
    pub fn set_overview_range(&mut self,start:f64,end:f64) {
        let a=start.clamp(-DAY,DAY);let b=end.clamp(-DAY,DAY);
        self.overview_range=(start.is_finite()&&end.is_finite()&&b>a).then_some([a,b]);
    }
    pub fn set_arrangement_overview_range(&mut self, start: f64, end: f64) {
        self.arrangement = true;
        self.set_overview_range(start, end);
    }
    /// The piano room follows a single clip. Never take an expanded view of
    /// one clip into a different part of the arrangement.
    pub fn set_clip_overview_range(&mut self, start: f64, end: f64) {
        self.arrangement = false;
        let previous = self.overview_range;
        self.set_overview_range(start, end);
        if previous != self.overview_range {
            self.overview_context = None;
        }
    }
    /// Keep the map steady when the visible interval shrinks. Only user
    /// navigation contributes extra room, so transport follow and temporary
    /// camera changes cannot permanently enlarge the map on their own.
    pub fn remember_view(&mut self, start: f64, seconds: f64) {
        let end = start + seconds;
        let [lo, hi] = self.overview_context.unwrap_or([start, end]);
        self.overview_context = Some([lo.min(start), hi.max(end)]);
    }
    fn overview_domain(&self,start:f64,seconds:f64)->[f64;2] {
        if let Some(Drag::Overview{domain,mode:OverviewDrag::Pan{free,..}})=self.drag {
            // Drag deltas stay in the captured scale. Keep the viewport
            // visible on the map as it travels past either end of the song.
            return if free { [domain[0].min(start),domain[1].max(start+seconds)] } else { domain };
        }
        let extent=self.overview_range.unwrap_or([0.,0.]);
        let [left, right] = self.overview_context.unwrap_or(extent);
        let lo=extent[0].min(left).min(start);
        let hi=extent[1].max(right).max(start+seconds).max(lo+MIN_SECONDS);
        [lo,hi]
    }
    pub fn cancel(&mut self) { self.drag = None; }
    pub fn active(&self) -> bool { self.drag.is_some() }
    pub fn geometry(&self, canvas: Rect, body: Rect, start: f64, seconds: f64,
        playhead: Option<f64>) -> Geometry {
        let min = canvas.top;
        let max = (canvas.top + canvas.height - ZOOM_HEIGHT - OVERVIEW_HEIGHT - 2.*GAP - LOOP_HEIGHT).max(min);
        // Drawing and hit testing share these three rows. Only the zoom row
        // carries the visible-time ruler. The entire overview is project time.
        let overview_top = (min + self.offset_y).clamp(min, max);
        let zoom_top = overview_top + OVERVIEW_HEIGHT + GAP;
        // Headers span the canvas even when lane controls occupy an edge.
        let left = canvas.left;
        let right = canvas.left + canvas.width;
        let x = |time: f64| body.left + (time - start) / seconds * body.width;
        let loop_left = x(self.range.start).clamp(left, right);
        let loop_right = x(self.range.end).clamp(left, right);
        let domain=self.overview_domain(start,seconds);
        let overview_x=|time:f64|left+((time-domain[0])/(domain[1]-domain[0])).clamp(0.,1.)*(right-left);
        let overview_left=overview_x(start);let overview_right=overview_x(start+seconds);
        Geometry {
            zoom: Rect { left, top: zoom_top, width: right-left, height: ZOOM_HEIGHT },
            overview:Rect{left,top:overview_top,width:right-left,height:OVERVIEW_HEIGHT},
            overview_window:Rect{left:overview_left,top:overview_top,width:(overview_right-overview_left).max(1.).min(right-overview_left),height:OVERVIEW_HEIGHT},
            overview_start:domain[0],overview_end:domain[1],
            loop_face: Rect { left: loop_left, top: zoom_top+ZOOM_HEIGHT+GAP,
                width: (loop_right-loop_left).max(1.), height: LOOP_HEIGHT },
            playhead: playhead.map(|time| Rect { left: x(time).clamp(body.left, body.left+body.width)-6.,
                top: body.top-20., width: 12., height: 12. }),
            lane_left: body.left, lane_width: body.width,
        }
    }
    pub fn over_zoom(&self, canvas: Rect, body: Rect, start: f64, seconds: f64, point: [f64;2]) -> bool {
        {let g=self.geometry(canvas,body,start,seconds,None);contains(g.zoom,point)||contains(g.overview,point)}
    }
    pub fn select_loop(&mut self, a: f64, b: f64) -> bool {
        if !a.is_finite() || !b.is_finite() || a == b || a.min(b)<0. || a.max(b)>DAY { return false; }
        self.range=LoopRange {start:a.min(b),end:a.max(b),enabled:true};
        true
    }
    /// Snap only to targets supplied by the owning timeline.
    /// `dt` and `screen_height` remain in the interface for owning timelines;
    /// overview dragging is direct; the separate zoom bar retains screen-edge velocity.
    pub fn update(&mut self, input: &Input, pressed: bool, canvas: Rect, body: Rect,
        start: &mut f64, seconds: &mut f64, playhead: Option<f64>, sample_rate: f64,
        dt: f64, screen_height: f64, snap: impl Fn(f64)->f64) -> Update {
        let mut out=Update::default();
        let Some(p)=input.pointer.filter(|p|p.iter().all(|v|v.is_finite())) else {self.cancel();return out;};
        if input.escape || body.width<=0. || !start.is_finite() || !seconds.is_finite() || *seconds<=0. {
            out.consumed=self.active();self.cancel();return out;
        }
        let g=self.geometry(canvas,body,*start,*seconds,playhead);
        let fraction=|x:f64|((x-body.left)/body.width).clamp(0.,1.);
        let wheel = input.wheel[1].is_finite() && input.wheel[1] != 0.;
        if self.drag.is_none() && (contains(g.overview, p) || contains(g.zoom, p))
            && ((pressed && !input.shift) || wheel)
        {
            // Capture before an outside click recenters or a wheel tick zooms.
            self.remember_view(*start, *seconds);
        }
        if pressed && self.drag.is_none() {
            self.drag=if g.playhead.is_some_and(|r|contains(r,p)) {
                Some(Drag::Playhead {offset:g.playhead.unwrap().left+6.-p[0]})
            } else if contains(g.zoom,p) {
                if input.shift {Some(Drag::Move{origin_y:p[1],offset:self.offset_y})}
                else{let f=fraction(p[0]);Some(Drag::Zoom{last:p,initial_seconds:*seconds,dy:0.,direction:0.,anchor_fraction:f,anchor_seconds:*start+f**seconds})}
            } else if contains(g.overview,p) {
                if input.shift { Some(Drag::Move {origin_y:p[1],offset:self.offset_y}) }
                else {
                    let domain=[g.overview_start,g.overview_end];
                    let time=domain[0]+((p[0]-g.overview.left)/g.overview.width).clamp(0.,1.)*(domain[1]-domain[0]);
                    let window=g.overview_window;
                    if !contains(window,p) {
                        *start = clamp_overview_start(time - *seconds * 0.5, *seconds, domain);
                    }
                    let free = self.arrangement && contains(window,p);
                    let mode=OverviewDrag::Pan{offset:time-*start,span:*seconds,origin_y:p[1],free};
                    Some(Drag::Overview{domain,mode})
                }
            } else if p[1]>=g.loop_face.top && p[1]<=g.loop_face.top+g.loop_face.height
                && p[0]>=g.zoom.left && p[0]<=g.zoom.left+g.zoom.width {
                let left=g.loop_face.left;let right=left+g.loop_face.width;
                if (p[0]-left).abs()<=8. {Some(Drag::Start)}
                else if (p[0]-right).abs()<=8. {Some(Drag::End)}
                else if p[0]>=left && p[0]<=right {Some(Drag::Loop {
                    offset:((*start+fraction(p[0])**seconds)*sample_rate.max(1.)).round()/sample_rate.max(1.)-self.range.start,
                    length:self.range.end-self.range.start})}
                else {None}
            } else {None};
            if self.active(){out.consumed=true;return out;}
        }
        if let Some(mut drag)=self.drag {
            out.consumed=true;
            // Cardinal ends capture when released. Do not turn release into a seek.
            if !input.left {self.cancel();return out;}
            let rate=if sample_rate.is_finite() && sample_rate>0. {sample_rate}else{44100.};
            let tick=1./rate;
            match &mut drag {
                Drag::Zoom {last,initial_seconds,dy,direction,anchor_fraction,anchor_seconds} => {
                    let dx=p[0]-last[0];let mut delta=p[1]-last[1];*last=p;
                    if delta.abs()>0.001 {*direction=delta.signum();}
                    let dt=if dt.is_finite(){dt.clamp(0.,0.1)}else{0.};
                    if p[1]<=1. && *direction<0. {delta-=420.*dt;}
                    else if p[1]>=screen_height-1. && *direction>0. {delta+=420.*dt;}
                    *dy+=delta;
                    let next=(*initial_seconds*(-*dy*0.01).exp()).clamp(MIN_SECONDS,MAX_SECONDS);
                    *anchor_seconds-=dx*next/body.width;
                    if dx!=0. || delta!=0. {
                        *seconds=next;*start=(*anchor_seconds-*anchor_fraction*next).clamp(-DAY,DAY-next);
                    }
                }
                Drag::Overview {domain,mode} => {
                    let time=domain[0]+((p[0]-g.overview.left)/g.overview.width).clamp(0.,1.)*(domain[1]-domain[0]);
                    let limit=MAX_SECONDS.min(domain[1]-domain[0]).max(MIN_SECONDS);
                    match mode {
                        OverviewDrag::Pan{offset,span,origin_y,free}=>{
                            // Down zooms in; horizontal movement pans. Preserve the
                            // grabbed time's relative position while scaling the view.
                            let fraction=(*offset / *span).clamp(0.,1.);
                            *seconds=(*span*((-*origin_y+p[1])/-120.).exp()).clamp(MIN_SECONDS,limit);
                            let next = time - fraction * *seconds;
                            *start = if *free { next.clamp(-DAY, DAY - *seconds) }
                                else { clamp_overview_start(next, *seconds, *domain) };
                        },
                    }
                }
                Drag::Move {origin_y,offset} => {
                    let limit=(canvas.height-ZOOM_HEIGHT-OVERVIEW_HEIGHT-LOOP_HEIGHT-2.*GAP).max(0.);
                    self.offset_y=(*offset+p[1]-*origin_y).clamp(0.,limit);
                }
                Drag::Playhead {offset} => {
                    let raw=((*start+fraction(p[0]+*offset)**seconds)*rate).round()/rate;
                    if raw<0. {
                        let shift=rebase_shift(raw,rate,self.rebase_quantum_seconds);
                        out.rebase=Some(Rebase{shift,seek:Some(raw+shift),range:LoopRange{
                            start:self.range.start+shift,end:self.range.end+shift,enabled:self.range.enabled}});
                    }else{out.seek=Some(raw.min(DAY));}
                }
                mode => {
                    let old=self.range;
                    let raw=(((*start+fraction(p[0])**seconds).clamp(-DAY,DAY)*rate).round())/rate;
                    let mut shift=if raw<0.{rebase_shift(raw,rate,self.rebase_quantum_seconds)}else{0.};
                    let target=if input.command {raw} else if let Drag::Loop{offset,length}=mode {
                        // Snap the actual edges while preserving the grab offset and length.
                        let start=raw-*offset;
                        let delta_a=snap(start)-start;
                        let delta_b=snap(start+*length)-(start+*length);
                        raw+if delta_a==0. || delta_b!=0. && delta_b.abs()<delta_a.abs(){delta_b}else{delta_a}
                    }else{snap(raw)};
                    if target.is_finite() {
                        let target=(target.clamp(-DAY,DAY)*rate).round()/rate;
                        let mut range=old;
                        match mode {
                            Drag::Start => range.start=target.min(range.end-tick),
                            Drag::End => range.end=target.max(range.start+tick).min(DAY),
                            Drag::Loop {offset,length} => {
                                range.start=(target-*offset).min(DAY-*length);
                                range.end=range.start+*length;
                            }
                            _=>unreachable!(),
                        }
                        // Original rebases the raw cursor before snapping and
                        // endpoint constraints, then rebases a still-negative
                        // body start a second time. Preserve that exact padding.
                        if matches!(mode,Drag::Loop{..}) && range.start+shift<0. {
                            shift+=rebase_shift(range.start+shift,rate,self.rebase_quantum_seconds);
                        }
                        if shift>0. {
                            range.start+=shift;range.end+=shift;
                            out.rebase=Some(Rebase{shift,seek:None,range});
                        }else{self.range=range;out.loop_changed=range!=old;}
                    }else{out.snap_unavailable=true;}
                }
            }
            self.drag=Some(drag);return out;
        }
        if self.arrangement && (contains(g.overview,p) || contains(g.zoom,p))
            && input.wheel[0].is_finite() && input.wheel[0] != 0. {
            self.remember_view(*start, *seconds);
            *start = (*start + input.wheel[0].clamp(-100.,100.) * 40. / body.width * *seconds)
                .clamp(-DAY, DAY - *seconds);
            out.consumed = true;
            return out;
        }
        if contains(g.zoom,p) && wheel {
            let f=fraction(p[0]);let anchor=*start+f**seconds;
            // Original uses sign only, not event magnitude, with no modifier.
            *seconds=(*seconds*if input.wheel[1]>0. {1.18}else{1./1.18}).clamp(MIN_SECONDS,MAX_SECONDS);
            *start=(anchor-f**seconds).clamp(-DAY,DAY-*seconds);out.consumed=true;
        }
        if contains(g.overview,p) && wheel {
            let domain=[g.overview_start,g.overview_end];
            let anchor=domain[0]+((p[0]-g.overview.left)/g.overview.width).clamp(0.,1.)*(domain[1]-domain[0]);
            let f=((anchor-*start)/ *seconds).clamp(0.,1.);
            *seconds=(*seconds*if input.wheel[1]>0. {1.18}else{1./1.18})
                .clamp(MIN_SECONDS,MAX_SECONDS).min(domain[1]-domain[0]);
            *start = clamp_overview_start(anchor - f * *seconds, *seconds, domain);
            out.consumed = true;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn canvas()->Rect {Rect{left:0.,top:0.,width:1000.,height:600.}}
    fn body()->Rect {Rect{left:100.,top:HEADER_HEIGHT,width:800.,height:600.-HEADER_HEIGHT}}
    fn input(x:f64,y:f64,left:bool)->Input {Input{pointer:Some([x,y]),left,..Default::default()}}
    fn step(b:&mut Bars,i:Input,pressed:bool,start:&mut f64,span:&mut f64)->Update {
        b.update(&i,pressed,canvas(),body(),start,span,None,48000.,1./60.,600.,|x|(x/2.).round()*2.)
    }
    fn close(a:f64,b:f64){assert!((a-b).abs()<1e-9,"{a} != {b}");}
    #[test] fn restored_zoom_drag_is_anchored_and_can_exceed_project_extent() {
        let mut b=Bars::default();b.set_overview_range(0.,16.);let(mut a,mut span)=(0.,16.);
        let g=b.geometry(canvas(),body(),a,span,None);
        assert!(g.overview.top+g.overview.height<g.zoom.top);
        assert!(g.zoom.top+g.zoom.height<g.loop_face.top);
        let initial=b.range;
        step(&mut b,input(500.,49.,true),true,&mut a,&mut span);
        step(&mut b,input(500.,39.,true),false,&mut a,&mut span);
        assert!(span>16.);close(a+span*0.5,8.);assert_eq!(b.range,initial);
        step(&mut b,input(500.,49.,true),false,&mut a,&mut span);close(a,0.);close(span,16.);
        step(&mut b,input(500.,49.,false),false,&mut a,&mut span);assert!(!b.active());
        let mut wheel=input(500.,49.,false);wheel.wheel=[0.,1.];step(&mut b,wheel,false,&mut a,&mut span);
        close(span,16.*1.18);assert_eq!(b.range,initial);
    }
    #[test] fn overview_top_is_part_of_the_project_gesture() {
        let mut b=Bars::default();b.set_overview_range(-100.,100.);let(mut a,mut span)=(10.,20.);
        let u=step(&mut b,input(600.,5.,true),true,&mut a,&mut span);
        assert!(u.consumed && u.seek.is_none());
        let u=step(&mut b,input(700.,5.,true),false,&mut a,&mut span);
        assert!(u.seek.is_none() && a > 10.);close(span,20.);
    }
    #[test] fn zoom_is_above_loop_with_shared_render_and_pointer_geometry() {
        let g=Bars::default().geometry(canvas(),body(),0.,16.,None);
        close(g.overview.top,canvas().top);
        close(g.zoom.top,g.overview.top+OVERVIEW_HEIGHT+GAP);
        close(g.loop_face.top,g.zoom.top+ZOOM_HEIGHT+GAP);
        assert!(g.loop_face.top+LOOP_HEIGHT<body().top);
        let mut b=Bars::default();b.set_overview_range(0.,64.);let(mut start,mut seconds)=(0.,16.);
        let mut wheel=input(500.,g.zoom.top+ZOOM_HEIGHT*0.5,false);wheel.wheel=[0.,1.];
        assert!(step(&mut b,wheel,false,&mut start,&mut seconds).consumed);
        assert!(seconds>16.);
    }
    #[test] fn stationary_grab_release_never_seeks_or_changes_viewport() {
        let mut b=Bars::default();let(mut a,mut s)=(5.,16.);
        for (held,pressed) in [(true,true),(true,false),(false,false)] {
            let u=step(&mut b,input(500.,56.,held),pressed,&mut a,&mut s);
            assert!(u.consumed);assert!(u.seek.is_none());assert!(!u.loop_changed);close(a,5.);close(s,16.);
        }
        assert!(!b.active());
    }
    #[test] fn overview_pan_uses_full_extent() {
        let mut b=Bars::default();b.set_overview_range(0.,64.);let(mut a,mut s)=(16.,16.);
        let g=b.geometry(canvas(),body(),a,s,None);let center=g.overview_window.left+g.overview_window.width*0.5;
        step(&mut b,input(center,20.,true),true,&mut a,&mut s);
        step(&mut b,input(center+g.zoom.width/8.,20.,true),false,&mut a,&mut s);close(a,24.);close(s,16.);
        // Moving the document bounds during capture must not rescale the drag.
        b.set_overview_range(0.,128.);
        step(&mut b,input(center+g.zoom.width/4.,20.,true),false,&mut a,&mut s);close(a,32.);close(s,16.);
    }
    #[test] fn overview_vertical_drag_zooms_at_grabbed_time() {
        let mut b=Bars::default();b.set_overview_range(0.,64.);let(mut a,mut s)=(16.,16.);
        let g=b.geometry(canvas(),body(),a,s,None);
        let x=g.overview_window.left+g.overview_window.width*0.5;
        step(&mut b,input(x,20.,true),true,&mut a,&mut s);
        step(&mut b,input(x,140.,true),false,&mut a,&mut s);
        close(s,16./std::f64::consts::E);close(a+s/2.,24.);
        step(&mut b,input(x,20.,true),false,&mut a,&mut s);close(a,16.);close(s,16.);
    }
    #[test]
    fn overview_release_keeps_half_width_even_with_the_whole_clip_visible() {
        for (left, right) in [(-8., 8.), (-16., 0.), (0., 16.)] {
            let mut b = Bars::default();
            let (mut a, mut s) = (left, right - left);
            let clip = [left + 6., left + 10.];
            b.set_overview_range(clip[0], clip[1]);
            let y = 12. + 120. * 2_f64.ln();
            for (py, down, pressed) in [(12., true, true), (y, true, false), (y, false, false)] {
                let update = step(&mut b, input(500., py, down), pressed, &mut a, &mut s);
                assert!(update.consumed && update.seek.is_none() && update.rebase.is_none());
            }
            assert!(!b.active());
            b.set_overview_range(clip[0], clip[1]);
            let g = b.geometry(canvas(), body(), a, s, None);
            close(g.overview_start, left);
            close(g.overview_end, right);
            close(g.overview_window.left, 250.);
            close(g.overview_window.width, 500.);
            close(a, left + 4.);
            close(s, 8.);
            // Click outside the outline, then pan back to the opposite edge.
            step(&mut b, input(0., 12., true), true, &mut a, &mut s);
            close(a, left);
            step(&mut b, input(1000., 12., true), false, &mut a, &mut s);
            close(a, right - s);
            step(&mut b, input(1000., 12., false), false, &mut a, &mut s);
            close(b.geometry(canvas(), body(), a, s, None).overview_window.width, 500.);
        }
    }

    #[test]
    fn wheel_zoom_keeps_context_through_rebase_and_allows_new_material() {
        for y in [12., 49.] {
            let mut b = Bars::default();
            let (mut a, mut s) = (-8., 16.);
            b.set_overview_range(0., 2.);
            let mut wheel = input(500., y, false);
            wheel.wheel = [0., -1.];
            for _ in 0..3 {
                assert!(step(&mut b, wheel.clone(), false, &mut a, &mut s).consumed);
                b.set_overview_range(0., 2.);
                let g = b.geometry(canvas(), body(), a, s, None);
                close(g.overview_window.width, 1000. * s / 16.);
                close(a + s / 2., 0.);
            }
            b.rebased(8., b.range);
            a += 8.;
            let g = b.geometry(canvas(), body(), a, s, None);
            close(g.overview_start, 0.);
            close(g.overview_end, 16.);
            b.set_overview_range(0., 48.);
            close(b.geometry(canvas(), body(), a, s, None).overview_end, 48.);
        }
    }

    #[test]
    fn overview_full_width_can_start_at_a_fractional_time() {
        let mut b = Bars::default();
        b.set_clip_overview_range(0.1, 0.9);
        let (mut a, mut s) = (0.1, 0.8);
        step(&mut b, input(500., 12., true), true, &mut a, &mut s);
        step(&mut b, input(510., 12., true), false, &mut a, &mut s);
        close(a, 0.1);
        close(s, 0.8);
    }

    #[test]
    fn piano_overview_does_not_inherit_a_previous_clips_navigation() {
        let mut b = Bars::default();
        b.set_clip_overview_range(10., 14.);
        b.remember_view(6., 12.);
        b.set_clip_overview_range(10., 14.);
        close(b.geometry(canvas(), body(), 10., 3., None).overview_start, 6.);
        b.set_clip_overview_range(30., 34.);
        let g = b.geometry(canvas(), body(), 31., 2., None);
        close(g.overview_start, 30.);
        close(g.overview_end, 34.);
    }

    #[test] fn wheel_is_unmodified_sign_only_and_pointer_anchored() {
        for magnitude in [1.,9.] {let mut b=Bars::default();b.set_overview_range(0.,64.);let(mut a,mut s)=(24.,16.);
            let mut i=input(500.,56.,false);i.wheel=[0.,magnitude];
            assert!(step(&mut b,i,false,&mut a,&mut s).consumed);close(s,16.*1.18);close(a+s/2.,32.);
        }
    }
    #[test] fn shift_moves_both_faces_and_clamps_complete_assembly_inside_canvas() {
        let mut b=Bars::default();let(mut a,mut s)=(0.,16.);let mut i=input(500.,56.,true);i.shift=true;
        step(&mut b,i.clone(),true,&mut a,&mut s);i.pointer=Some([500.,2000.]);step(&mut b,i.clone(),false,&mut a,&mut s);
        let g=b.geometry(canvas(),body(),a,s,None);close(g.loop_face.top+g.loop_face.height,600.);close(g.loop_face.top-(g.zoom.top+g.zoom.height),10.);
        i.pointer=Some([500.,-2000.]);step(&mut b,i,false,&mut a,&mut s);close(b.geometry(canvas(),body(),a,s,None).overview.top,0.);
        close(a,0.);close(s,16.);
    }
    #[test] fn overview_geometry_tracks_visible_interval_and_keeps_loop_unchanged() {
        let mut b=Bars::default();let original=b.geometry(canvas(),body(),16.,16.,None).loop_face;
        b.set_overview_range(0.,64.);let g=b.geometry(canvas(),body(),16.,16.,None);
        close(g.overview_window.left,g.zoom.left+g.zoom.width*0.25);
        close(g.overview_window.width,g.zoom.width*0.25);
        close(g.loop_face.left,original.left);close(g.loop_face.width,original.width);
        assert_eq!(b.range,LoopRange::default());
    }
    #[test] fn loop_handles_use_eight_point_hit_region_and_cannot_cross() {
        let mut b=Bars::default();let(mut a,mut s)=(0.,16.);
        step(&mut b,input(608.,78.,true),true,&mut a,&mut s); // end at 600, +8 hit margin
        assert!(b.active());step(&mut b,input(100.,78.,true),false,&mut a,&mut s);
        close(b.range.end,1./48000.);assert!(!b.range.enabled);
    }
    #[test] fn command_bypasses_loop_snap_and_body_drag_preserves_length() {
        let mut b=Bars::default();b.range=LoopRange{start:2.,end:10.,enabled:false};let(mut a,mut s)=(0.,16.);
        step(&mut b,input(400.,78.,true),true,&mut a,&mut s);
        let mut i=input(463.,78.,true);i.command=true;let u=step(&mut b,i,false,&mut a,&mut s);
        assert!(u.loop_changed);close(b.range.start,3.26);close(b.range.end-b.range.start,8.);assert!(!b.range.enabled);
    }
    #[test] fn loop_drag_snaps_target_without_enabling_transport() {
        let mut b=Bars::default();let(mut a,mut s)=(0.,16.);
        step(&mut b,input(600.,78.,true),true,&mut a,&mut s);
        step(&mut b,input(663.,78.,true),false,&mut a,&mut s);close(b.range.end,12.);assert!(!b.range.enabled);
        assert!(b.select_loop(9.,3.));assert_eq!(b.range,LoopRange{start:3.,end:9.,enabled:true});
    }
    #[test] fn pointer_loss_and_escape_cancel_capture() {
        for escape in [false,true] {
            let mut b=Bars::default();let(mut a,mut s)=(0.,16.);
            step(&mut b,input(500.,56.,true),true,&mut a,&mut s);
            let mut i=input(600.,40.,true);i.escape=escape;
            if !escape {i.pointer=None;}
            step(&mut b,i,false,&mut a,&mut s);assert!(!b.active());close(a,0.);close(s,16.);
        }
    }
    #[test] fn panel_resize_preserves_zoom_and_loop_capture() {
        for y in [56.,78.] {
            let mut b=Bars::default();b.set_overview_range(0.,64.);let(mut a,mut s)=(0.,16.);
            step(&mut b,input(500.,y,true),true,&mut a,&mut s);
            let mut c=canvas();c.width-=100.;
            let mut lane=body();lane.width-=100.;
            let update=b.update(&input(550.,y+2.,true),false,c,lane,&mut a,&mut s,None,48000.,0.01,600.,|x|x);
            assert!(b.active() && update.consumed);
            assert!(if y==78. {update.loop_changed} else {a!=0.});
        }
    }
    #[test] fn playhead_handle_drags_continuously_but_grab_is_inert() {
        let mut b=Bars::default();let(mut a,mut s)=(0.,16.);
        let g=b.geometry(canvas(),body(),a,s,Some(4.));let r=g.playhead.unwrap();
        let mut i=input(r.left+6.,r.top+6.,true);
        assert!(b.update(&i,true,canvas(),body(),&mut a,&mut s,Some(4.),48000.,0.,600.,|x|x).seek.is_none());
        i.pointer=Some([500.,r.top+6.]);close(b.update(&i,false,canvas(),body(),&mut a,&mut s,Some(4.),48000.,0.,600.,|x|x).seek.unwrap(),8.);
    }
    #[test]fn negative_loop_drag_proposes_original_free_clock_rebase_before_mutating(){
        let mut b=Bars::default();let(mut a,mut span)=(-4.,16.);let before=b.range;
        step(&mut b,input(300.,78.,true),true,&mut a,&mut span);
        let mut i=input(200.,78.,true);i.command=true;
        let u=step(&mut b,i,false,&mut a,&mut span);let r=u.rebase.unwrap();
        close(r.shift,4.);close(r.range.start,2.);close(r.range.end,14.);
        assert_eq!(b.range,before);assert!(!u.loop_changed);assert!(b.active());
        b.rebased(r.shift,r.range);a+=r.shift;
        close(b.geometry(canvas(),body(),a,span,None).loop_face.left,200.);
    }
    #[test]fn negative_playhead_rebase_uses_single_clock_four_quarter_quantum(){
        let mut b=Bars::default();b.rebase_quantum_seconds=2.;let(mut a,mut span)=(-4.,16.);
        let g=b.geometry(canvas(),body(),a,span,Some(0.));let h=g.playhead.unwrap();
        let mut i=input(h.left+6.,h.top+6.,true);
        b.update(&i,true,canvas(),body(),&mut a,&mut span,Some(0.),48000.,0.,600.,|x|x);
        i.pointer=Some([200.,h.top+6.]);let u=b.update(&i,false,canvas(),body(),&mut a,&mut span,Some(0.),48000.,0.,600.,|x|x);
        let r=u.rebase.unwrap();close(r.shift,6.);close(r.seek.unwrap(),4.);assert_eq!(b.range,LoopRange::default());
    }

}

//! Listener-driven Fibonacci batches with shared material transmission.
use super::geometry::{Connection, Geometry};
use super::*;
use std::collections::BTreeMap;
pub(crate) const RAYS: usize = 20;
#[derive(Clone, Copy)]
pub(crate) struct Segment {
    pub from: V,
    pub to: V,
    pub source: Option<u64>,
    pub kind: &'static str,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Source {
    pub id: u64,
    pub position: V,
    pub channel: usize,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Response {
    pub id: u64,
    pub channel: usize,
    pub source: V,
    pub gain: f64,
    pub pre_falloff: f64,
    pub occluded: bool,
    pub direction: V,
    pub pan: f64,
    pub hf_alpha: f64,
    pub echo_delay: f64,
    pub echo_gain: f64,
    pub escape: f64,
}
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Listener {
    pub position: V,
    pub forward: V,
    pub up: V,
}
#[derive(Default, Clone)]
struct Accum {
    checks: usize,
    clear_probes: usize,
    pressure: V,
    initial: V,
    direction: V,
    directions: usize,
}

impl Accum {
    fn observe(&mut self, bands: V) {
        self.checks += 1;
        self.pressure = add(self.pressure, bands);
    }

    // Average actual connections, not wall lengths. An open connection
    // survives even when the other rays cross metres of masonry. Escape
    // into sky informs room statistics but says nothing about a source.
    fn sample_probe(&mut self, g: &impl Geometry, point: V, source: V) {
        if g.clear_connection(point,source) { self.clear_probes += 1; }
    }

    fn transmission(&self, probes: usize) -> V {
        let probe = ratio(self.clear_probes as f64, probes);
        self.pressure.map(|sum| (probe + (1. - probe) * ratio(sum, self.checks)).clamp(0.,1.))
    }
}

/// Visibility samples in real openings help a sparse ray set find them
/// even when they subtend less than the angle between two listener rays.
/// Store the shortest clear distance from the listener to each sample.
/// No source receives credit until its final connection is also clear.
fn reachable_openings(g: &impl Geometry, listener: V) -> Vec<(V, f64)> {
    let points = g.openings();
    let mut reached = Vec::with_capacity(points.len());
    for &p in points {
        if g.clear_connection(listener,p) {
            reached.push((p, length(sub(p,listener))));
        }
    }
    // A pair of successive openings can lead around a corner. Only use
    // points reached directly for the first leg to keep this work bounded.
    let direct = reached.len();
    for &p in points {
        if reached[..direct].iter().any(|(q,_)| *q == p) { continue; }
        let best = reached[..direct].iter().filter_map(|&(q,dist)| {
            g.clear_connection(q,p).then(|| dist + length(sub(p,q)))
        }).min_by(f64::total_cmp);
        if let Some(dist) = best { reached.push((p,dist)); }
    }
    reached
}

fn initial_connection(g: &impl Geometry, listener: V, source: V, openings: &[(V,f64)]) -> Connection {
    let mut result = g.connection(listener,source);
    if result.obstruction.is_some() {
        let direct = length(sub(source,listener)).max(4.);
        // Spend one of the repeated centre samples per verified opening.
        // Account for the excess path length relative to cabinet falloff.
        let mut contribution = 0.;
        for &(point, travel) in openings {
            if g.clear_connection(point,source) {
                contribution += direct / (travel + length(sub(source,point))).max(4.);
            }
        }
        let fraction = (contribution / RAYS as f64).min(1.);
        result.bands = result.bands.map(|wall| wall + fraction * (1. - wall));
    }
    result
}

fn probes(listener: Listener) -> [V; 6] {
    let right = unit(cross(listener.forward, listener.up));
    let up = unit(cross(right, listener.forward));
    [right, mul(right, -1.), listener.forward, mul(listener.forward, -1.), up, mul(up, -1.)]
        .map(|axis| add(listener.position, mul(axis, 0.4)))
}

/// Cabinet identity is independent of ChucK channel numbers and source IDs.
/// A blocked centre ray terminates the diagnostic ribbon only. Never use it
/// to gate the estimated level when rendering a cabinet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CabinetResponse {
    pub id: u64,
    pub source: V,
    pub obstruction: Option<V>,
    pub pre_falloff: [f32;3],
}
impl CabinetResponse {
    pub fn matches(&self, c: &line_array::Cabinet) -> bool {
        self.id == c.id && self.source == c.position
    }
}

struct CabinetProbe {
    response: CabinetResponse,
    accum: Accum,
}

impl CabinetProbe {
    fn new(g: &impl Geometry, listener: Listener, c: &line_array::Cabinet, openings: &[(V,f64)]) -> Self {
        let path = initial_connection(g,listener.position,c.position,openings);
        Self {
            response: CabinetResponse {
                id: c.id, source: c.position, obstruction: path.obstruction, pre_falloff: [0.;3],
            },
            accum: Accum { initial: path.bands, ..Default::default() },
        }
    }
}

struct Ray {
    position: V,
    direction: V,
    bounce: usize,
    initialized: bool,
    finished: bool,
    escaped: bool,
    blue_sum: f64,
    blue_count: usize,
    blue_max: f64,
    last: Vec<Option<V>>,
}
struct Batch {
    listener: Listener,
    sources: Vec<Source>,
    rays: Vec<Ray>,
    accum: Vec<Accum>,
    rig: Vec<CabinetProbe>,
    probes: [V; 6],
    probes_done: usize,
    next: usize,
    finished: usize,
    published: usize,
    escapes: usize,
    blue_sum: f64,
    blue_count: usize,
    blue_max: f64,
    revision: u64,
}
// Geometry is immutable for a revision. Reuse only exact visibility queries;
// never reduce the ray budget or suspend live game audio to improve DAW FPS.
#[derive(Default)]
struct VisibilityCache {
    revision: Option<u64>,
    entries: std::collections::HashMap<[u64;7],bool>,
}
struct VisibleGeometry<'a,G> { geometry:&'a G, cache:std::cell::RefCell<VisibilityCache> }
impl<G:Geometry> Geometry for VisibleGeometry<'_,G> {
    fn revision(&self)->u64 {self.geometry.revision()}
    fn connection(&self,a:V,b:V)->Connection {self.geometry.connection(a,b)}
    fn openings(&self)->&[V] {self.geometry.openings()}
    fn clear_connection(&self,a:V,b:V)->bool {self.geometry.clear_connection(a,b)}
    fn trace(&self,o:V,d:V,n:f64)->Option<super::geometry::Hit> {self.geometry.trace(o,d,n)}
    fn wall_distance(&self,a:V,b:V,n:f64)->f64 {self.geometry.wall_distance(a,b,n)}
    fn visible(&self,a:V,b:V,n:f64)->bool {
        let key=[a[0].to_bits(),a[1].to_bits(),a[2].to_bits(),b[0].to_bits(),b[1].to_bits(),b[2].to_bits(),n.to_bits()];
        if let Some(value)=self.cache.borrow().entries.get(&key) {return *value;}
        let value=self.geometry.visible(a,b,n);
        let mut cache=self.cache.borrow_mut();
        if cache.entries.len()>=1024 {cache.entries.clear();}
        cache.entries.insert(key,value);
        value
    }
}
#[derive(Default)]
pub(crate) struct State {
    visibility: VisibilityCache,
    batch: Option<Batch>,
    last_complete: Option<f64>,
    pub responses: BTreeMap<u64, Response>,
    pub rig: Vec<CabinetResponse>,
    settled_rig: Option<(u64, Listener)>,
    pub version: u64,
    pub escape: Option<f64>,
    pub debug: Vec<Segment>,
}
fn ratio(x: f64, n: usize) -> f64 {
    if n > 0 { x / n as f64 } else { 0. }
}
fn fibonacci(i: usize) -> V {
    let z = 1. - 2. * (i as f64 + 0.5) / RAYS as f64;
    let r = (1. - z * z).max(0.).sqrt();
    let phi = 2.39996323 * i as f64;
    [r * phi.cos(), r * phi.sin(), z]
}
impl Batch {
    fn new(listener: Listener, sources: &[Source], g: &impl Geometry, cabinets: &[line_array::Cabinet]) -> Self {
        let openings = reachable_openings(g, listener.position);
        Self {
            listener,
            sources: sources.to_vec(),
            rays: (0..RAYS)
                .map(|i| Ray {
                    position: listener.position,
                    direction: fibonacci(i),
                    bounce: 0,
                    initialized: false,
                    finished: false,
                    escaped: false,
                    blue_sum: 0.,
                    blue_count: 0,
                    blue_max: 0.,
                    last: vec![None; sources.len()],
                })
                .collect(),
            accum: sources.iter().map(|s| Accum {
                initial: initial_connection(g,listener.position,s.position,&openings).bands,
                ..Default::default()
            }).collect(),
            next: 0,
            finished: 0,
            published: 0,
            escapes: 0,
            blue_sum: 0.,
            blue_count: 0,
            blue_max: 0.,
            revision: g.revision(),
            probes: probes(listener),
            probes_done: 0,
            rig: cabinets.iter().map(|c| CabinetProbe::new(g, listener, c, &openings)).collect(),
        }
    }
    fn finish(&mut self, i: usize) {
        let ray = &mut self.rays[i];
        if ray.finished {
            return;
        }
        ray.finished = true;
        self.finished += 1;
        if ray.escaped {
            self.escapes += 1;
        } else if ray.blue_count > 0 {
            self.blue_sum += ray.blue_sum;
            self.blue_count += ray.blue_count;
            self.blue_max = self.blue_max.max(ray.blue_max);
        }
        for (s, dir) in ray.last.iter().enumerate() {
            if let Some(d) = dir {
                self.accum[s].direction = add(self.accum[s].direction, *d);
                self.accum[s].directions += 1;
            }
        }
    }
    fn step<G: Geometry>(&mut self, g: &G, debug: &mut Vec<Segment>, work_limit: usize) {
        let (mut work, mut attempts) = (0, 0);
        while work < work_limit && self.finished < RAYS && attempts < RAYS {
            let i = self.next;
            self.next = (self.next + 1) % RAYS;
            attempts += 1;
            if self.rays[i].finished {
                continue;
            }
            if self.rays[i].bounce >= 6 {
                self.finish(i);
                work += 1;
                continue;
            }
            let ray = &mut self.rays[i];
            if !ray.initialized {
                for a in &mut self.accum { a.observe(a.initial); }
                for c in &mut self.rig { c.accum.observe(c.accum.initial); }
                // Sample one offset per ray. A probe on the other side of
                // a thin wall cannot make that surface disappear.
                if self.probes_done < self.probes.len() {
                    let point = &mut self.probes[self.probes_done];
                    if !g.clear_connection(self.listener.position,*point) {
                        *point = self.listener.position;
                    }
                    for (a, source) in self.accum.iter_mut().zip(&self.sources) {
                        a.sample_probe(g,*point,source.position);
                    }
                    for c in &mut self.rig {
                        c.accum.sample_probe(g,*point,c.response.source);
                    }
                    self.probes_done += 1;
                }
                ray.initialized = true;
            }
            let Some(hit) = g.trace(ray.position, ray.direction, 64.) else {
                ray.escaped = true;
                self.finish(i);
                work += 1;
                continue;
            };
            if ray.bounce > 0 && debug.len() < 16384 {
                debug.push(Segment {
                    from: ray.position,
                    to: hit.position,
                    source: None,
                    kind: "reflection",
                });
            }
            let blue = g.visible(hit.position, self.listener.position, 64.);
            let blue_dir = unit(sub(hit.position, self.listener.position));
            if blue {
                let n = length(sub(hit.position, self.listener.position));
                ray.blue_sum += n;
                ray.blue_count += 1;
                ray.blue_max = ray.blue_max.max(n);
            }
            // Start on the incident side of the hit. Starting on the
            // mathematical surface lets a zero-thickness face see through
            // itself when the source is behind it.
            let normal = if dot(ray.direction,hit.normal) > 0. {
                mul(hit.normal,-1.)
            } else { hit.normal };
            let point = add(hit.position, mul(normal, 0.0001));
            for (s, source) in self.sources.iter().enumerate() {
                let path = g.connection(point,source.position);
                self.accum[s].observe(path.bands);
                if path.obstruction.is_none() && blue { ray.last[s] = Some(blue_dir); }
                if debug.len() < 16384 {
                    debug.push(Segment {
                        from: hit.position,
                        to: path.obstruction.unwrap_or(source.position),
                        source: Some(source.id),
                        kind: if path.obstruction.is_none() { "visible" } else { "blocked" },
                    });
                }
            }
            // Full direct coverage gives the indirect term zero weight.
            for cabinet in &mut self.rig {
                if cabinet.accum.clear_probes == self.probes.len() { continue; }
                let path = g.connection(point, cabinet.response.source);
                cabinet.accum.observe(path.bands);
            }
            ray.direction = unit(sub(
                ray.direction,
                mul(hit.normal, 2. * dot(ray.direction, hit.normal)),
            ));
            ray.position = point;
            ray.bounce += 1;
            work += 1;
        }
    }
    fn publish<G: Geometry>(
        &self,
        g: &G,
        listener: Listener,
        previous: &BTreeMap<u64, Response>,
        final_update: bool,
        metres_per_unit: f64,
    ) -> BTreeMap<u64, Response> {
        let escape = ratio(self.escapes as f64, self.finished);
        let avg = ratio(self.blue_sum, self.blue_count);
        let echo_gain = if avg > 0. {
            (avg / (avg + 6.) * (1. - escape)).clamp(0., 1.)
        } else {
            0.
        };
        let right = unit(cross(listener.forward, listener.up));
        self.sources
            .iter()
            .enumerate()
            .map(|(s, source)| {
                let a = &self.accum[s];
                let p = self.listener.position;
                let ear = [-0.6, 0.6]
                    .iter()
                    .filter(|offset| g.visible(add(p, mul(right, **offset)), source.position, 64.))
                    .count();
                // The ambient VM takes one broadband gain. The cabinet
                // mixer has three real bands and consumes all three.
                let gain = a.transmission(self.probes_done)[1];
                let occluded = gain < 0.2;
                let average = if a.directions > 0 {
                    mul(a.direction, 1. / a.directions as f64)
                } else {
                    [0.; 3]
                };
                let mut direction = if length(average) > 1e-4 {
                    unit(average)
                } else {
                    [0.; 3]
                };
                let direct = sub(source.position, p);
                let use_direct = final_update && ear > 0 && length(direct) > 1e-4;
                let has_direction = use_direct || length(direction) > 1e-4;
                if use_direct {
                    direction = unit(direct);
                }
                if let Some(old) = previous.get(&source.id) {
                    if !final_update {
                        direction = old.direction;
                    } else if !use_direct {
                        let old_direction = if length(old.direction) < 1e-4 {
                            direction
                        } else {
                            old.direction
                        };
                        direction = if has_direction {
                            let mixed = add(mul(old_direction, 0.75), mul(direction, 0.25));
                            if length(mixed) > 1e-4 {
                                unit(mixed)
                            } else {
                                mixed
                            }
                        } else {
                            old_direction
                        };
                    }
                }
                (
                    source.id,
                    Response {
                        id: source.id,
                        channel: source.channel,
                        source: source.position,
                        gain,
                        pre_falloff: gain,
                        occluded,
                        direction,
                        pan: 0.,
                        hf_alpha: 0.,
                        echo_delay: self.blue_max * metres_per_unit / 343.,
                        echo_gain,
                        escape,
                    },
                )
            })
            .collect()
    }
}
impl State {
    pub fn batch_active(&self) -> bool {
        self.batch.is_some()
    }
    pub fn invalidate(&mut self) {
        *self = Self::default();
    }
    pub fn advance<G: Geometry>(
        &mut self,
        g: &G,
        listener: Listener,
        sources: &[Source],
        now: f64,
        metres_per_unit: f64,
    ) -> Result<(), String> {
        self.advance_budgeted(g, listener, sources, now, metres_per_unit, 6)
    }
    pub fn advance_budgeted<G: Geometry>(
        &mut self, g: &G, listener: Listener, sources: &[Source],
        now: f64, metres_per_unit: f64, work_limit: usize,
    ) -> Result<(), String> {
        self.advance_with_cabinets(g, listener, sources, &[], now, metres_per_unit, work_limit)
    }

    pub fn advance_with_cabinets<G: Geometry>(
        &mut self, g: &G, listener: Listener, sources: &[Source], cabinets: &[line_array::Cabinet],
        now: f64, metres_per_unit: f64, work_limit: usize,
    ) -> Result<(), String> {
        let mut cache=std::mem::take(&mut self.visibility);
        if cache.revision!=Some(g.revision()) {
            cache.entries.clear(); cache.revision=Some(g.revision());
        }
        let geometry=VisibleGeometry {geometry:g,cache:std::cell::RefCell::new(cache)};
        let result=self.advance_cached(&geometry,listener,sources,cabinets,now,metres_per_unit,work_limit);
        self.visibility=geometry.cache.into_inner();
        result
    }
    fn advance_cached<G:Geometry>(&mut self,g:&G,listener:Listener,sources:&[Source],cabinets:&[line_array::Cabinet],now:f64,metres_per_unit:f64,work_limit:usize)->Result<(),String> {
        if sources.len() > 17
            || cabinets.len() > line_array::MAX_CABINETS
            || cabinets.iter().any(|c| c.position.iter().any(|v| !v.is_finite()))
            || sources
                .iter()
                .any(|s| s.id == 0 || s.channel >= 17 || s.position.iter().any(|n| !n.is_finite()))
            || !now.is_finite()
            || !metres_per_unit.is_finite()
            || metres_per_unit <= 0.
            || [listener.position, listener.forward, listener.up]
                .iter()
                .flatten()
                .any(|n| !n.is_finite())
            || length(cross(listener.forward, listener.up)) < 1e-6
        {
            return Err("invalid acoustic frame".into());
        }
        let mut ids = std::collections::BTreeSet::new();
        if sources.iter().any(|s| !ids.insert(s.id)) {
            return Err("duplicate acoustic source identity".into());
        }
        if sources.is_empty() && cabinets.is_empty() {
            self.invalidate();
            return Ok(());
        }
        self.responses.retain(|id, _| ids.contains(id));
        // Cabinet removal, reordering or relocation invalidates even a
        // completed batch during the quiet interval between observations.
        if self.rig.len() != cabinets.len()
            || self.rig.iter().zip(cabinets).any(|(r,c)| !r.matches(c))
        {
            self.rig.clear();
            self.settled_rig = None;
            self.batch = None;
            self.last_complete = None;
        }
        let changed = self.batch.as_ref().is_some_and(|b| {
            b.revision != g.revision()
                || b.sources.len() != sources.len()
                || b.sources
                    .iter()
                    .zip(sources)
                    .any(|(a, b)| a.id != b.id || a.channel != b.channel)
        });
        if changed {
            self.batch = None;
            self.last_complete = None;
            self.debug.clear();
        }
        if work_limit > 0 && self.batch.is_none() && self.last_complete.is_none_or(|t| now < t || now - t >= 0.4) {
            // A stationary receiver with the same immutable geometry and rig
            // would repeat identical queries. Reuse only a completed estimate.
            let targets = if self.settled_rig == Some((g.revision(), listener)) {
                &[][..]
            } else {
                self.settled_rig = None;
                cabinets
            };
            self.batch = Some(Batch::new(listener, sources, g, targets));
            self.debug.clear();
        }
        if let Some(b) = self.batch.as_mut() {
            let previous_probes = b.probes_done;
            b.step(g, &mut self.debug, work_limit);
            let publishing = b.finished > 0 && (b.finished != b.published || b.finished == RAYS);
            // Publish an early estimate even inside enclosed rooms where no
            // ray escapes before bounce six. Never overwrite settled levels
            // with an incomplete direct probe set on a subsequent batch.
            let probes_ready = previous_probes < 6 && b.probes_done == 6;
            if !b.rig.is_empty() && (self.rig.is_empty() || probes_ready || (publishing && b.probes_done == 6)) {
                self.rig.clear();
                self.rig.extend(b.rig.iter().map(|c| CabinetResponse {
                    pre_falloff: c.accum.transmission(b.probes_done)
                        .map(|v| v as f32),
                    ..c.response
                }));
            }
            if publishing {
                self.responses = b.publish(
                    g,
                    listener,
                    &self.responses,
                    b.finished == RAYS,
                    metres_per_unit,
                );
                self.version += 1;
                self.escape = Some(ratio(b.escapes as f64, b.finished));
                b.published = b.finished;
            }
            if b.finished == RAYS {
                if !b.rig.is_empty() {
                    self.settled_rig = Some((b.revision, b.listener));
                }
                self.last_complete = Some(now);
                self.batch = None;
            }
        }
        // Ray batches retain their sampled scene, but moving sources must not
        // inherit an old batch position during the 0.4-second publication gap.
        // Keep reflected directions until a current direct path is established.
        for source in sources {
            if let Some(response) = self.responses.get_mut(&source.id) {
                response.source = source.position;
                response.channel = source.channel;
                if g.visible(listener.position, source.position, 64.) {
                    response.direction = unit(sub(source.position, listener.position));
                }
            }
        }
        Ok(())
    }
}
/// Cardinal head response: refreshed every frame, separate from ray publication.
pub(crate) fn head_response(r: &mut Response, listener: Listener, rate: f64) {
    let distance = length(sub(r.source, listener.position));
    r.gain = (r.pre_falloff * (4. / distance.max(4.)).powf(1.5)).clamp(0., 1.);
    let right = unit(cross(listener.forward, listener.up));
    let direction_length = length(r.direction);
    let direction = if direction_length > 1e-4 {
        unit(r.direction)
    } else {
        [0.; 3]
    };
    let width = ((distance - 2.) / 5.).clamp(0., 1.);
    r.pan = dot(direction, right).clamp(-1., 1.) * width * width * (3. - 2. * width);
    // The original treats an absent direction as forward-facing (no head
    // shadow), rather than applying a side-facing low-pass filter.
    let dot_forward = if direction_length > 1e-4 {
        dot(direction, unit(listener.forward)).clamp(-1., 1.)
    } else {
        1.
    };
    let t = ((1. - dot_forward) * 0.5).clamp(0., 1.);
    let head = 18000. * (2000_f64 / 18000.).powf(t);
    let air = 18000. * (7500_f64 / 18000.).powf(((distance - 4.) / 56.).clamp(0., 1.));
    r.hf_alpha = if rate > 0. {
        (1. - (-2. * std::f64::consts::PI * head.min(air) / rate).exp()).clamp(0., 1.)
    } else {
        0.
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_visibility_reuse_invalidates_on_endpoints_and_geometry_revision() {
        struct Count { calls:std::cell::Cell<usize>, revision:u64 }
        impl Geometry for Count {
            fn revision(&self)->u64 {self.revision}
            fn trace(&self,_:V,_:V,_:f64)->Option<super::super::geometry::Hit> {None}
            fn wall_distance(&self,_:V,_:V,_:f64)->f64 {0.}
            fn visible(&self,a:V,b:V,_:f64)->bool {self.calls.set(self.calls.get()+1);a[0]<=b[0]}
        }
        let mut g=Count{calls:std::cell::Cell::new(0),revision:1};
        let mut state=State::default();
        let mut source=Source{id:1,channel:0,position:[1.,0.,0.]};
        // A completed response makes the current direct-path check run each
        // frame; work_limit=0 isolates that exact query from reflection work.
        state.responses.insert(1,Response{id:1,channel:0,source:source.position,gain:0.,pre_falloff:1.,occluded:false,direction:[0.;3],pan:0.,hf_alpha:0.,echo_delay:0.,echo_gain:0.,escape:0.});
        state.advance_budgeted(&g,listener(),&[source],0.,1.,0).unwrap();
        state.advance_budgeted(&g,listener(),&[source],0.01,1.,0).unwrap();
        assert_eq!(g.calls.get(),1);
        assert_eq!(state.responses[&1].direction,[1.,0.,0.]);
        source.position=[-1.,0.,0.];
        state.advance_budgeted(&g,listener(),&[source],0.02,1.,0).unwrap();
        assert_eq!(g.calls.get(),2);
        // Occlusion keeps the previously reflected direction, exactly as the
        // uncached algorithm does; moving endpoints must never reuse visibility.
        assert_eq!(state.responses[&1].direction,[1.,0.,0.]);
        g.revision=2;
        state.advance_budgeted(&g,listener(),&[source],0.03,1.,0).unwrap();
        assert_eq!(g.calls.get(),3);
        let mut moved=listener();moved.position=[-2.,0.,0.];
        state.advance_budgeted(&g,moved,&[source],0.04,1.,0).unwrap();
        assert_eq!(g.calls.get(),4);
    }
    struct Open;
    impl Geometry for Open {
        fn revision(&self) -> u64 {
            1
        }
        fn trace(&self, _: V, _: V, _: f64) -> Option<super::super::geometry::Hit> {
            None
        }
        fn wall_distance(&self, _: V, _: V, _: f64) -> f64 {
            0.
        }
    }
    fn listener() -> Listener {
        Listener {
            position: [0.; 3],
            forward: [0., 0., -1.],
            up: [0., 1., 0.],
        }
    }
    #[test]
    fn open_field_escapes_without_echo_and_preserves_source_identity() {
        let mut s = State::default();
        let source = Source {
            id: 9,
            position: [0., 0., -8.],
            channel: 12,
        };
        for i in 0..4 {
            s.advance(&Open, listener(), &[source], i as f64 / 60., 1.)
                .unwrap();
        }
        let r = s.responses[&9];
        assert_eq!(r.escape, 1.);
        assert_eq!(r.pre_falloff, 1.);
        assert_eq!(r.echo_gain, 0.);
        assert_eq!(r.channel, 12);
        assert_eq!(r.direction, [0., 0., -1.]);
        s.advance(&Open, listener(), &[], 0.1, 1.).unwrap();
        assert!(s.responses.is_empty());
    }
    #[test]
    fn distance_is_applied_once_and_head_turn_changes_pan() {
        let mut r = Response {
            id: 1,
            channel: 12,
            source: [8., 0., 0.],
            gain: 1.,
            pre_falloff: 1.,
            occluded: false,
            direction: [1., 0., 0.],
            pan: 0.,
            hf_alpha: 0.,
            echo_delay: 0.,
            echo_gain: 0.,
            escape: 1.,
        };
        head_response(&mut r, listener(), 48000.);
        let gain = r.gain;
        assert!((gain - 0.5f64.powf(1.5)).abs() < 1e-10);
        assert!((r.pan - 1.).abs() < 1e-10);
        head_response(&mut r, listener(), 48000.);
        assert_eq!(r.gain, gain);
        head_response(
            &mut r,
            Listener {
                forward: [1., 0., 0.],
                ..listener()
            },
            48000.,
        );
        assert!(r.pan.abs() < 1e-10);
    }
    #[test]
    fn moving_source_pose_updates_between_completed_ray_batches() {
        let mut s = State::default();
        let mut source = Source {
            id: 9,
            position: [0., 0., -8.],
            channel: 12,
        };
        for i in 0..4 {
            s.advance(&Open, listener(), &[source], i as f64 / 60., 1.)
                .unwrap();
        }
        let version = s.version;
        source.position = [8., 0., 0.];
        s.advance(&Open, listener(), &[source], 0.1, 1.).unwrap();
        assert_eq!(s.version, version);
        let mut response = s.responses[&9];
        assert_eq!(response.source, source.position);
        head_response(&mut response, listener(), 48000.);
        assert!((response.pan - 1.).abs() < 1e-10);
        assert!((response.gain - 0.5f64.powf(1.5)).abs() < 1e-10);
    }
}

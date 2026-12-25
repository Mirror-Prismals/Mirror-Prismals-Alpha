//! World-anchored grass crowns with explicit near blades and matching distant
//! tuft silhouettes. This is display vegetation; the turf solver owns roots,
//! cutting and soil. Neither camera travel nor wind changes the landform.
use super::{State, forest::View, math::*, packet::Geometry};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};

const TILE: f64 = 4.;
// Nine persistent crowns per square metre before habitat thinning. Each has
// multiple blades; the previous sparse lawn left the ground largely exposed.
const CROWNS: usize = 12;
const RANGE: f64 = 80.;
const DENSITY_START: f64 = 32.;
const BASE_TAPER_END: f64 = 64.;
const CACHE_RANGE: f64 = RANGE + 16.;
const LITTER_TRIANGLES: usize = 14;
#[derive(Clone, Copy, Hash, PartialEq, Eq)]
struct Key {
    face: u8,
    x: i64,
    z: i64,
}
#[derive(Clone)]
struct Crown {
    root: V,
    up: V,
    seed: u64,
    height: f64,
    width: f64,
    color: [f32; 3],
    tuft_color: [f32; 3],
    fringe_rank: f64,
    woodland: f64,
    arch: f64,
}
#[derive(Clone, Copy)]
struct Footprint {
    position: V,
    time: f64,
}

// Keep only the last ordered selection. Owning the selected crowns lets tile
// eviction reclaim the rest without leaving stale indices into the tile map.
struct Draw {
    crown: Crown,
    grass_level: Option<usize>,
    leaves: usize,
}
struct Selection {
    view: View,
    range: f64,
    budget: usize,
    clearings: Vec<(V, f64)>,
    exclusions: Value,
    draws: Vec<Draw>,
    omitted: usize,
    triangles: usize,
}
#[derive(Default)]
pub(crate) struct GroundCover {
    tiles: HashMap<Key, Vec<Crown>>,
    centers: HashMap<Key, V>,
    surface: Value,
    field: Option<crate::physics::matter::world_field::Field>,
    support: HashMap<u64, bool>,
    selection: Option<Selection>,
    footprints: VecDeque<Footprint>,
    last_time: f64,
}

fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn key_seed(k: Key) -> u64 {
    hash(
        (k.x as u64).wrapping_mul(0x632be59bd9b4e019)
            ^ (k.z as u64).wrapping_mul(0x9e3779b97f4a7c15)
            ^ (k.face as u64).wrapping_mul(0xd6e8feb86659fd93),
    )
}

fn fringe_rank(root: V, seed: u64) -> f64 {
    // A fixed world field lets distant grass break into patches instead of
    // uniformly peppering an annulus. Per-crown variation softens patch edges.
    // This is cached with the crown, never resampled from the camera or clock.
    let p = root.map(|v| v / 6.);
    let cell = p.map(|v| v.floor() as i64);
    let t = p.map(|v| {
        let f = v - v.floor();
        f * f * (3. - 2. * f)
    });
    let mut field = 0.;
    for z in 0..2 {
        for y in 0..2 {
            for x in 0..2 {
                let key = ((cell[0] + x as i64) as u64).wrapping_mul(0x632be59bd9b4e019)
                    ^ ((cell[1] + y as i64) as u64).wrapping_mul(0x9e3779b97f4a7c15)
                    ^ ((cell[2] + z as i64) as u64).wrapping_mul(0xd6e8feb86659fd93);
                let weight = (if x == 0 { 1. - t[0] } else { t[0] })
                    * (if y == 0 { 1. - t[1] } else { t[1] })
                    * (if z == 0 { 1. - t[2] } else { t[2] });
                field += random(key, 86) * weight;
            }
        }
    }
    0.8 * smooth(0.18, 0.82, field) + 0.2 * random(seed, 85)
}

fn visible_at_distance(c: &Crown, distance: f64, range: f64) -> bool {
    // Keep the established inner falloff and stretch its sparse tail. Averaging
    // the envelopes retains every old selection without filling the middle
    // distance so heavily that the shared geometry budget cuts the fringe off.
    let start = density_start(range);
    let inner = 1. - smooth(start, range.min(BASE_TAPER_END), distance);
    let outer = 1. - smooth(start, range, distance);
    let density = (inner + outer) * 0.5;
    distance < range && c.fringe_rank < density
}

fn density_start(range: f64) -> f64 {
    // Extending the tail must not also push the full-density region outward.
    (range * 0.5).min(DENSITY_START)
}

fn normal(k: Key, x: f64, z: f64) -> V {
    let a = k.face as usize / 2;
    let mut p = [0.; 3];
    p[a] = if k.face % 2 == 0 { 1. } else { -1. };
    p[(a + 1) % 3] = (k.x as f64 + x) * TILE / crate::terrain::RADIUS;
    p[(a + 2) % 3] = (k.z as f64 + z) * TILE / crate::terrain::RADIUS;
    unit(p)
}

/// Shared traveling field: adjacent crowns receive correlated gusts, with a
/// slower broad front and smaller ripples. World position fixes wave phase.
pub(crate) fn wind_velocity(root: V, time: f64) -> V {
    let up = unit(root);
    let (east, north) = basis(up);
    let phase = root[0] * 0.071 + root[2] * 0.053 + root[1] * 0.009;
    let front =
        0.55 + 0.30 * (phase - time * 1.17).sin() + 0.15 * (phase * 0.31 - time * 0.43).sin();
    add(
        mul(east, 0.45 + front * 0.9),
        mul(north, 0.22 + (phase * 0.6 - time * 0.63).sin() * 0.18),
    )
}

fn build(k: Key) -> Vec<Crown> {
    use crate::terrain::regions::{self, Region};
    let center = normal(k, 0.5, 0.5);
    if crate::terrain::nightworld::active(center)
        || matches!(
            regions::region(center),
            Region::Desert | Region::Ocean | Region::Polar | Region::Snow
        )
    {
        return vec![];
    }
    let sample = crate::terrain::sample(center);
    if sample.soil_depth < 0.12 || crate::terrain::drainage::water(center).is_some() {
        return vec![];
    }
    let woodland = crate::terrain::woodland::density(center).clamp(0., 1.);
    let seed = key_seed(k);
    let mut out = Vec::with_capacity(CROWNS * CROWNS);
    for iz in 0..CROWNS {
        for ix in 0..CROWNS {
            let id = hash(seed ^ ((iz * CROWNS + ix) as u64).wrapping_mul(0xa0761d6478bd642f));
            // Shared low-frequency patch variation gives open glades, sparse forest
            // litter and lush wet colonies without a per-frame density lottery.
            let patch = 0.5 + 0.5 * (center[0] * 0.15 + center[2] * 0.11).sin();
            let density = (0.96 - woodland * 0.30) * (0.72 + 0.28 * patch);
            if random(id, 1) > density {
                continue;
            }
            let x = (ix as f64 + 0.18 + 0.64 * random(id, 2)) / CROWNS as f64;
            let z = (iz as f64 + 0.18 + 0.64 * random(id, 3)) / CROWNS as f64;
            // Actual unchanged landform sampling occurs only when a persistent
            // tile is built. Corner interpolation can float grass on ridges.
            let (root, up) = ground_anchor(normal(k, x, z));
            let wet = sample.moisture.clamp(0., 1.);
            // Fine woodland grasses and sedges grow among litter. A minority
            // of moisture-loving clumps stays taller; this is not one uniform
            // species of upright, half-metre lawn blade.
            let sedge = wet > 0.6 && random(id, 74) < 0.28;
            let height = (0.14 + 0.14 * wet + 0.10 * random(id, 4))
                * (1. - woodland * 0.18)
                * if sedge { 1.30 } else { 1. };
            let straw = random(id, 5) < (0.09 + 0.14 * (1. - wet));
            let variation = (0.83 + 0.27 * random(id, 6)) as f32;
            let color = if straw {
                [0.33, 0.30, 0.115]
            } else {
                [0.17, 0.34, 0.065]
            }
            .map(|v| v * variation);
            let mut crown = Crown {
                root,
                up,
                seed: id,
                height,
                width: 0.20 + 0.12 * random(id, 7),
                color,
                tuft_color: [0.; 3],
                fringe_rank: fringe_rank(root, id),
                woodland,
                arch: if sedge {
                    0.45
                } else {
                    0.8 + random(id, 75) * 0.4
                },
            };
            crown.tuft_color = mean_blade_color(&crown);
            out.push(crown);
        }
    }
    out
}

fn ground_anchor(radial: V) -> (V, V) {
    let radial = unit(radial);
    let root = mul(
        radial,
        crate::terrain::RADIUS + crate::terrain::height(radial) - 0.015,
    );
    (root, crate::terrain::surface_normal(radial))
}

fn excluded(root: V, up: V, state: &State, input: &Value) -> bool {
    if state.clearings.iter().any(|(p, r)| {
        let d = sub(root, *p);
        length(sub(d, mul(up, dot(d, up)))) < *r + 0.12
    }) {
        return true;
    }
    // Application-owned disturbed-ground exclusions carry world centre/radius.
    // They change display only; no terrain or simulation ownership moves here.
    input["ground_cover_exclusions"]
        .as_array()
        .is_some_and(|areas| {
            areas.iter().any(|a| {
                let Some(p) = a["position"].as_array().filter(|p| p.len() == 3) else {
                    return false;
                };
                let Some(radius) = a["radius"].as_f64() else {
                    return false;
                };
                let Some(point) = p.iter().map(Value::as_f64).collect::<Option<Vec<_>>>() else {
                    return false;
                };
                let d = sub(root, [point[0], point[1], point[2]]);
                radius.is_finite() && radius > 0. && length(sub(d, mul(up, dot(d, up)))) < radius
            })
        })
}

impl GroundCover {
    fn feet(&mut self, input: &Value, eye: V, time: f64) {
        if time < self.last_time {
            self.footprints.clear();
        }
        self.last_time = time;
        while self.footprints.front().is_some_and(|f| time - f.time > 4.0) {
            self.footprints.pop_front();
        }
        // Only an explicit player contact creates trampling. Spectator/security
        // cameras never deform vegetation merely by looking at it.
        let p = input["ground_contact_position"]
            .as_array()
            .filter(|p| p.len() == 3)
            .and_then(|p| p.iter().map(Value::as_f64).collect::<Option<Vec<_>>>())
            .map(|p| [p[0], p[1], p[2]]);
        let Some(position) =
            p.filter(|p| p.iter().all(|v| v.is_finite()) && length(sub(*p, eye)) < 4.)
        else {
            return;
        };
        if self
            .footprints
            .back()
            .is_none_or(|f| length(sub(position, f.position)) > 0.12 || time - f.time > 0.16)
        {
            self.footprints.push_back(Footprint { position, time });
            while self.footprints.len() > 32 {
                self.footprints.pop_front();
            }
        }
    }
    fn contact(&self, c: &Crown, time: f64) -> V {
        let mut push = [0.; 3];
        for f in &self.footprints {
            let delta = sub(c.root, f.position);
            let tangent = sub(delta, mul(c.up, dot(delta, c.up)));
            let distance = length(tangent);
            let gain = (1. - smooth(0.10, 0.75, distance)) * (1. - smooth(0., 4., time - f.time));
            if gain > 0. {
                push = add(push, mul(unit(tangent), gain * 0.75));
            }
        }
        let len = length(push);
        if len > 0.9 {
            mul(push, 0.9 / len)
        } else {
            push
        }
    }
    pub(crate) fn append(
        &mut self,
        state: &State,
        input: &Value,
        view: &View,
        range: f64,
        budget: usize,
        out: &mut Geometry,
    ) {
        let time = input["time"]
            .as_f64()
            .filter(|t| t.is_finite())
            .unwrap_or(0.);
        self.feet(input, view.eye, time);
        let range = range.min(RANGE);
        if self.surface != input["ground_cover_surface"] {
            self.surface = input["ground_cover_surface"].clone();
            self.field = input
                .get("ground_cover_surface")
                .and_then(|v| crate::physics::matter::world_field::Field::from_surface(v).ok());
            self.support.clear();
            self.selection = None;
        }
        // Clocks and footprints affect the emitted pose only. Any change to
        // visibility, exclusions, support or the available budget reselects.
        if !self.selection.as_ref().is_some_and(|s| {
            s.view == *view && s.range == range && s.budget == budget
                && s.clearings == state.clearings
                && s.exclusions == input["ground_cover_exclusions"]
        }) {
            self.selection = self.select(state, input, view, range, budget);
        }
        let Some(selection) = &self.selection else {
            out.metadata["ground_cover"] = json!({"triangles":0,"range_m":range});
            return;
        };
        let start = out.indices.len();
        let mut near = 0;
        let mut cards = 0;
        let mut litter_triangles = 0;
        for draw in &selection.draws {
            let c = &draw.crown;
            if let Some(level) = draw.grass_level {
                let contact = self.contact(c, time);
                emit_visible(c, view.eye, time, contact, level, out);
                if level == 0 { near += 1; } else { cards += 1; }
            }
            if draw.leaves != 0 {
                litter_triangles += draw.leaves * LITTER_TRIANGLES;
                emit_litter(c, view.eye, draw.leaves, out);
            }
        }
        debug_assert_eq!(out.indices.len() - start, selection.triangles * 3);
        out.metadata["ground_cover"] = json!({"triangles":(out.indices.len()-start)/3,
            "near_crowns":near,"silhouette_crowns":cards,"budget_omitted_crowns":selection.omitted,
            "litter_triangles":litter_triangles,
            "cached_tiles":self.tiles.len(),"range_m":range,"density_falloff_start_m":density_start(range),
            "distance_transition":"world-fixed patch thinning at unchanged blade height",
            "wind":"world-correlated traveling gusts",
            "contact_records":self.footprints.len(),"terrain":"sampled without modifying landform"});
    }

    fn select(&mut self, state: &State, input: &Value, view: &View, range: f64, budget: usize) -> Option<Selection> {
        let up = unit(view.eye);
        let max = up.iter().map(|v| v.abs()).fold(0., f64::max);
        let ground_height = crate::terrain::height(up);
        let altitude = length(view.eye) - crate::terrain::RADIUS - ground_height;
        let mut keys = Vec::new();
        if budget < 2 || altitude > range + 4. {
            return None;
        }
        let count = (range / TILE).ceil() as i64 + 2;
        for axis in 0..3 {
            if up[axis].abs() < max - (range + TILE) * 3. / crate::terrain::RADIUS {
                continue;
            }
            let cx = (up[(axis + 1) % 3] / up[axis].abs() * crate::terrain::RADIUS / TILE).floor()
                as i64;
            let cz = (up[(axis + 2) % 3] / up[axis].abs() * crate::terrain::RADIUS / TILE).floor()
                as i64;
            for x in cx - count..=cx + count {
                for z in cz - count..=cz + count {
                    let key = Key {
                        face: (axis * 2 + usize::from(up[axis] < 0.)) as u8,
                        x,
                        z,
                    };
                    let n = normal(key, 0.5, 0.5);
                    if n[(axis + 1) % 3].abs() > n[axis].abs()
                        || n[(axis + 2) % 3].abs() > n[axis].abs()
                    {
                        continue;
                    }
                    let estimate = mul(n, crate::terrain::RADIUS + ground_height);
                    if !view.visible(estimate, 12.) {
                        continue;
                    }
                    let p = *self.centers.entry(key).or_insert_with(|| {
                        mul(n, crate::terrain::RADIUS + crate::terrain::height(n))
                    });
                    let d = length(sub(p, view.eye));
                    if d < range + TILE && view.visible(p, 4.5) {
                        keys.push((d, key));
                    }
                }
            }
        }
        keys.sort_by(|a, b| {
            a.0.total_cmp(&b.0)
                .then(a.1.x.cmp(&b.1.x))
                .then(a.1.z.cmp(&b.1.z))
        });
        let mut draws = self.selection.take().map(|s| s.draws).unwrap_or_default();
        draws.clear();
        let mut omitted = 0;
        let mut used = 0;
        for (_, key) in keys {
            if used + 2 > budget {
                // Do not cold-build offscreen/farther tiles after the packet
                // can no longer accept even one silhouette.
                omitted += 1;
                break;
            }
            let crowns = self.tiles.entry(key).or_insert_with(|| build(key));
            for c in crowns.iter() {
                let d = length(sub(c.root, view.eye));
                if d > range
                    || !view.visible(add(c.root, mul(c.up, c.height * 0.5)), c.width + c.height)
                    || excluded(c.root, c.up, state, input)
                {
                    continue;
                }
                // Thin grass before support/mesh work, without changing the
                // independent litter layer in smaller diagnostic ranges.
                let grass_visible = visible_at_distance(c, d, range);
                if !grass_visible && !(c.woodland > 0.25 && d < 19.) {
                    continue;
                }
                let supported = *self.support.entry(c.seed).or_insert_with(|| {
                    !self.field.as_ref().is_some_and(|f| {
                        f.refined(c.root) || f.rest_distance(sub(c.root, mul(c.up, 0.08))) > 0.
                    }) && crate::terrain::drainage::water(unit(c.root)).is_none()
                });
                if !supported {
                    continue;
                }
                let grassy = grass_visible && random(c.seed, 80) < 1. - c.woodland * 0.42;
                let level = usize::from(d >= 7. + 1.5 * random(c.seed, 50));
                let needed = if !grassy {
                    0
                } else if level == 0 {
                    45
                } else {
                    2
                };
                // Keep the nearby physical blades and the single distant
                // silhouette inside the existing shared packet bound.
                if used + needed > budget {
                    omitted += 1;
                    continue;
                }
                used += needed;
                let litter = if c.woodland > 0.25 {
                    if d < 6. {
                        2
                    } else if d < 12. {
                        1
                    } else if d < 19. && random(c.seed, 81) < 0.35 {
                        1
                    } else {
                        0
                    }
                } else {
                    0
                };
                let available = (budget - used) / LITTER_TRIANGLES;
                let leaves = litter.min(available);
                used += leaves * LITTER_TRIANGLES;
                if grassy || leaves != 0 {
                    draws.push(Draw { crown: c.clone(), grass_level: grassy.then_some(level), leaves });
                }
            }
        }
        if self.tiles.len() > 2048 {
            self.tiles.retain(|k, _| {
                length(sub(
                    mul(normal(*k, 0.5, 0.5), crate::terrain::RADIUS),
                    mul(up, crate::terrain::RADIUS),
                )) < CACHE_RANGE
            });
            self.support.clear();
        }
        if self.centers.len() > 4096 {
            self.centers
                .retain(|_, p| length(sub(*p, view.eye)) < CACHE_RANGE);
        }
        Some(Selection {
            view: *view, range, budget, clearings: state.clearings.clone(),
            exclusions: input["ground_cover_exclusions"].clone(),
            draws, omitted, triangles: used,
        })
    }
}

fn blade_seed(c: &Crown, blade: usize) -> u64 {
    hash(c.seed ^ (blade as u64).wrapping_mul(0x9e3779b97f4a7c15))
}

fn blade_color(c: &Crown, seed: u64) -> [f32; 3] {
    let dry = random(seed, 91) < 0.16 + c.woodland * 0.13;
    let target = if dry {
        [0.30, 0.245, 0.115]
    } else {
        [0.18, 0.255, 0.075]
    };
    let blend = if dry {
        0.55 + 0.35 * random(seed, 92)
    } else {
        0.18 + 0.40 * random(seed, 92)
    } as f32;
    std::array::from_fn(|k| c.color[k] * (1. - blend) + target[k] * blend)
}

fn mean_blade_color(c: &Crown) -> [f32; 3] {
    let mut color = [0.; 3];
    for blade in 0..15 {
        let value = blade_color(c, blade_seed(c, blade));
        for k in 0..3 {
            color[k] += value[k] / 15.;
        }
    }
    color
}

#[cfg(test)]
fn emit(c: &Crown, eye: V, time: f64, contact: V, level: usize, range: f64, out: &mut Geometry) {
    if !visible_at_distance(c, length(sub(c.root, eye)), range) {
        return;
    }
    emit_visible(c, eye, time, contact, level, out);
}

fn emit_visible(c: &Crown, eye: V, time: f64, contact: V, level: usize, out: &mut Geometry) {
    let (east, north) = basis(c.up);
    let wind = wind_velocity(c.root, time);
    let flatten = (1. - length(contact) * 0.6).max(0.35);
    // Distance changes membership, never the size of a surviving blade/tuft.
    let h = c.height;
    let motion = add(mul(wind, h * 0.18), mul(contact, h));
    if level == 0 {
        for blade in 0..15 {
            let seed = blade_seed(c, blade);
            let clump_angle = random(c.seed, 44) * std::f64::consts::TAU;
            let angle = clump_angle + (random(seed, 0) - 0.5) * 4.8;
            let dir = add(mul(east, angle.cos()), mul(north, angle.sin()));
            let side = unit(cross(dir, c.up));
            let root = add(c.root, mul(dir, random(seed, 1) * c.width * 0.46));
            let height = h * (0.42 + 0.88 * random(seed, 2));
            let blade_color = blade_color(c, seed);
            let width = 0.0025 + random(seed, 3) * 0.0025;
            let lean = add(
                mul(dir, height * c.arch * (0.40 + 0.90 * random(seed, 4))),
                motion,
            );
            let droop = 0.95 + 0.50 * random(seed, 93);
            let curve = |t: f64| {
                add(
                    add(
                        root,
                        mul(c.up, height * (1.95 * t - droop * t * t) * flatten),
                    ),
                    mul(lean, t * t),
                )
            };
            let base = out.vertices.len() as u32;
            for j in 0..=2 {
                let t = [0., 0.67, 1.][j];
                let center = curve(t);
                let tangent = add(
                    mul(c.up, height * (1.95 - 2. * droop * t) * flatten),
                    mul(lean, 2. * t),
                );
                let normal = unit(cross(side, tangent));
                let w = width * (1. - t).powf(0.8);
                for sign in [-1., 1.] {
                    let p = sub(add(center, mul(side, w * sign)), eye);
                    vertex(
                        out,
                        p,
                        normal,
                        [(sign * 0.5 + 0.5) as f32, t as f32],
                        blade_color,
                        8.,
                        (0.45 + 0.42 * t) as f32,
                        random(seed, 5) as f32,
                    );
                }
            }
            for j in 0..2u32 {
                let i = base + j * 2;
                out.indices.extend([i, i + 1, i + 2]);
                if j == 0 {
                    out.indices.extend([i + 1, i + 3, i + 2]);
                }
            }
        }
    }
    // Nearby clumps are actual bent leaf geometry. Silhouette cards are only
    // used after the 7–8.5m transition, where their individual blades are small.
    // One card has comparable projected blade area to the fifteen near blades.
    // The former two-card middle band doubled coverage as the camera approached.
    if level > 0 {
        let angle = random(c.seed, 30) * std::f64::consts::TAU;
        let side = add(mul(east, angle.cos()), mul(north, angle.sin()));
        let normal = unit(cross(side, add(mul(c.up, h * flatten), motion)));
        let base = out.vertices.len() as u32;
        for (x, y) in [(-1., 0.), (1., 0.), (-1., 1.), (1., 1.)] {
            let p = sub(
                add(
                    add(
                        add(c.root, mul(side, c.width * x)),
                        mul(c.up, h * y * flatten),
                    ),
                    mul(motion, y * y),
                ),
                eye,
            );
            vertex(
                out,
                p,
                normal,
                [(x * 0.5 + 0.5) as f32, y as f32],
                c.tuft_color,
                9.,
                (0.45 + 0.4 * y) as f32,
                random(c.seed, 31) as f32 * 997.,
            );
        }
        out.indices
            .extend([base, base + 1, base + 2, base + 1, base + 3, base + 2]);
    }
}

fn emit_litter(c: &Crown, eye: V, count: usize, out: &mut Geometry) {
    let (east, north) = basis(c.up);
    for leaf in 0..count {
        let seed = hash(c.seed ^ (leaf as u64).wrapping_mul(0xd6e8feb86659fd93) ^ 0x6c6974746572);
        let angle = random(seed, 0) * std::f64::consts::TAU;
        let axis = add(mul(east, angle.cos()), mul(north, angle.sin()));
        let side = unit(cross(c.up, axis));
        let center = add(
            add(c.root, mul(c.up, 0.021 + random(seed, 1) * 0.004)),
            add(
                mul(east, (random(seed, 2) - 0.5) * 0.20),
                mul(north, (random(seed, 3) - 0.5) * 0.20),
            ),
        );
        // 6–13 cm dry leaves. Some are lobed maple/oak-like leaves; others are
        // narrower pointed ovals. Every outline is asymmetric, never a regular
        // octagon. Edge cup, midrib and longitudinal curl are actual geometry.
        let length = 0.055 + random(seed, 4) * 0.065;
        let width = length * (0.46 + random(seed, 5) * 0.27);
        let curl = 0.006 + random(seed, 6) * 0.012;
        let colors = [
            [0.25, 0.135, 0.065],
            [0.31, 0.22, 0.135],
            [0.39, 0.30, 0.18],
            [0.245, 0.21, 0.16],
        ];
        let color = colors[(seed % 4) as usize].map(|v| v * (0.87 + random(seed, 7) as f32 * 0.22));
        let lobed = [
            [0., -0.55],
            [0.13, -0.28],
            [0.40, -0.36],
            [0.28, -0.07],
            [0.50, 0.07],
            [0.25, 0.21],
            [0.15, 0.43],
            [0., 0.55],
            [-0.17, 0.43],
            [-0.25, 0.20],
            [-0.49, 0.08],
            [-0.27, -0.06],
            [-0.39, -0.34],
            [-0.12, -0.27],
        ];
        let outline: [[f64; 2]; LITTER_TRIANGLES] = std::array::from_fn(|i| {
            let p = if seed % 3 == 0 {
                let theta = -std::f64::consts::FRAC_PI_2
                    + i as f64 * std::f64::consts::TAU / LITTER_TRIANGLES as f64;
                [theta.cos() * 0.46, theta.sin() * 0.55]
            } else {
                lobed[i]
            };
            [
                (p[0] * (0.90 + random(seed, 20 + i as u64) * 0.18)).clamp(-0.495, 0.495),
                p[1],
            ]
        });
        let twist = (random(seed, 8) - 0.5) * 0.6;
        let point = |p: [f64; 2]| {
            add(
                center,
                add(
                    add(mul(side, p[0] * width), mul(axis, p[1] * length)),
                    mul(
                        c.up,
                        curl * (p[0].abs() * 1.6
                            + (p[1] + 0.12).powi(2) * 2.
                            + twist * p[0] * p[1]),
                    ),
                ),
            )
        };
        let mid = add(center, mul(c.up, curl * 0.18));
        for i in 0..LITTER_TRIANGLES {
            let mut uv_a = outline[i];
            let mut uv_b = outline[(i + 1) % LITTER_TRIANGLES];
            let mut a = point(uv_a);
            let mut b = point(uv_b);
            if dot(cross(sub(a, mid), sub(b, mid)), c.up) < 0. {
                std::mem::swap(&mut a, &mut b);
                std::mem::swap(&mut uv_a, &mut uv_b);
            }
            let n = unit(cross(sub(a, mid), sub(b, mid)));
            let start = out.vertices.len() as u32;
            for (p, uv) in [
                (mid, [0.5, 0.5]),
                (a, [uv_a[0] + 0.5, uv_a[1] / 1.1 + 0.5]),
                (b, [uv_b[0] + 0.5, uv_b[1] / 1.1 + 0.5]),
            ] {
                vertex(
                    out,
                    sub(p, eye),
                    n,
                    [uv[0] as f32, uv[1] as f32],
                    color,
                    10.,
                    0.86,
                    random(seed, 9) as f32,
                );
                let v = out.vertices.last_mut().unwrap();
                v[12] = 0.12;
                v[13] = 0.88;
            }
            out.indices.extend([start, start + 1, start + 2]);
        }
    }
}

fn vertex(
    out: &mut Geometry,
    p: V,
    n: V,
    uv: [f32; 2],
    color: [f32; 3],
    material: f32,
    occlusion: f32,
    seed: f32,
) {
    out.vertices.push([
        p[0] as f32,
        p[1] as f32,
        p[2] as f32,
        n[0] as f32,
        n[1] as f32,
        n[2] as f32,
        uv[0],
        uv[1],
        color[0],
        color[1],
        color[2],
        material,
        0.58,
        0.72,
        occlusion,
        seed,
    ]);
}

#[cfg(test)]
#[path = "GroundCoverTests.rs"]
mod traversal_tests;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn persistent_roots_use_actual_landform_height_and_slope() {
        for p in [
            [0., crate::terrain::RADIUS, 0.],
            [4137., crate::terrain::RADIUS, -112.],
            [-210., crate::terrain::RADIUS, 97.],
        ] {
            let radial = unit(p);
            let (root, up) = ground_anchor(radial);
            assert!(
                (length(root) - (crate::terrain::RADIUS + crate::terrain::height(radial) - 0.015))
                    .abs()
                    < 1e-7
            );
            assert!(length(sub(up, crate::terrain::surface_normal(radial))) < 1e-10);
            assert!((length(up) - 1.).abs() < 1e-8);
            let mut c = crown();
            c.root = root;
            c.up = up;
            let eye = add(root, mul(up, 1.7));
            let mut mesh = packet();
            emit(&c, eye, 2., [0.; 3], 0, 44., &mut mesh);
            for blade in 0..15 {
                for side in 0..2 {
                    let v = mesh.vertices[blade * 6 + side];
                    let world = add(eye, [v[0] as f64, v[1] as f64, v[2] as f64]);
                    assert!(
                        dot(sub(world, root), up).abs() < 1e-6,
                        "blade foot must stay on the sampled ground tangent"
                    );
                }
            }
        }
    }
    fn crown() -> Crown {
        let mut crown = Crown {
            root: [0., crate::terrain::RADIUS, 0.],
            up: [0., 1., 0.],
            seed: 42,
            height: 0.4,
            width: 0.32,
            color: [0.1, 0.25, 0.05],
            tuft_color: [0.; 3],
            fringe_rank: fringe_rank([0., crate::terrain::RADIUS, 0.], 42),
            woodland: 0.,
            arch: 1.,
        };
        crown.tuft_color = mean_blade_color(&crown);
        crown
    }
    fn packet() -> Geometry {
        Geometry {
            origin: [0.; 3],
            revision: 0,
            vertices: vec![],
            indices: vec![],
            metadata: json!({}),
        }
    }
    #[test]
    fn grass_root_stays_fixed_while_tips_follow_wind() {
        let c = crown();
        let eye = add(c.root, [0., 1.7, 3.]);
        let mut a = packet();
        let mut b = packet();
        emit(&c, eye, 0., [0.; 3], 0, 44., &mut a);
        emit(&c, eye, 3., [0.; 3], 0, 44., &mut b);
        assert_eq!(a.indices.len() / 3, 45);
        assert_eq!(a.indices, b.indices);
        for blade in 0..15 {
            for side in 0..2 {
                assert_eq!(
                    &a.vertices[blade * 6 + side][..3],
                    &b.vertices[blade * 6 + side][..3]
                );
            }
        }
        assert_ne!(&a.vertices[4][..3], &b.vertices[4][..3]);
        assert!(a.vertices.iter().flatten().all(|v| v.is_finite()));
    }
    #[test]
    fn distant_cover_keeps_crown_identity_and_real_budget() {
        let c = crown();
        let eye = add(c.root, [0., 1.7, 3.]);
        for (level, triangles) in [(0, 45), (1, 2)] {
            let mut out = packet();
            emit(&c, eye, 1., [0.; 3], level, 44., &mut out);
            assert_eq!(out.indices.len() / 3, triangles);
            assert!(
                out.indices
                    .iter()
                    .all(|&i| (i as usize) < out.vertices.len())
            );
            assert!(out.vertices.iter().all(|v| if level == 0 {
                v[11] == 8.
            } else {
                v[11] == 9.
            }));
        }
    }
    #[test]
    fn spectator_does_not_trample_and_explicit_steps_recover() {
        let c = crown();
        let eye = add(c.root, [0., 1.7, 0.]);
        let mut cover = GroundCover::default();
        cover.feet(&json!({}), eye, 1.);
        assert!(cover.footprints.is_empty());
        cover.feet(
            &json!({"ground_contact_position":add(c.root,[0.2,0.,0.])}),
            eye,
            1.,
        );
        assert!(length(cover.contact(&c, 1.)) > 0.1);
        cover.feet(&json!({}), eye, 6.);
        assert_eq!(cover.contact(&c, 6.), [0.; 3]);
    }
    #[test]
    fn close_clumps_use_only_varied_bent_leaf_geometry() {
        let mut c = crown();
        c.color = [0.17, 0.34, 0.065];
        let eye = add(c.root, [0., 1.7, 3.]);
        let mut out = packet();
        emit(&c, eye, 1., [0.; 3], 0, 44., &mut out);
        assert_eq!(out.vertices.len(), 15 * 6);
        assert!(out.vertices.iter().all(|v| v[11] == 8.));
        let colors: std::collections::HashSet<_> = out
            .vertices
            .iter()
            .map(|v| [v[8].to_bits(), v[9].to_bits(), v[10].to_bits()])
            .collect();
        assert!(colors.len() > 8);
        assert!(
            (0..15).any(|blade| out.vertices[blade * 6 + 4][1] < out.vertices[blade * 6 + 2][1]),
            "some tips should droop below the blade shoulder"
        );
    }
    #[test]
    fn forest_litter_is_curled_grounded_and_upward_wound() {
        let c = crown();
        let eye = add(c.root, [0., 1.7, 0.]);
        let mut out = packet();
        emit_litter(&c, eye, 3, &mut out);
        assert_eq!(out.indices.len() / 3, 3 * LITTER_TRIANGLES);
        for v in &out.vertices {
            assert_eq!(v[11], 10.);
            assert_eq!(v[12], 0.12);
            assert_eq!(v[13], 0.88);
            assert!((0.0..=1.0).contains(&v[6]) && (0.0..=1.0).contains(&v[7]));
            let height = dot(
                sub(add(eye, [v[0] as f64, v[1] as f64, v[2] as f64]), c.root),
                c.up,
            );
            assert!((0.01..0.06).contains(&height));
        }
        for ids in out.indices.chunks_exact(3) {
            let p: [V; 3] = std::array::from_fn(|j| {
                let v = out.vertices[ids[j] as usize];
                [v[0] as f64, v[1] as f64, v[2] as f64]
            });
            assert!(dot(cross(sub(p[1], p[0]), sub(p[2], p[0])), c.up) > 0.);
        }
        for leaf in out.vertices.chunks_exact(LITTER_TRIANGLES * 3) {
            let points: Vec<V> = leaf
                .iter()
                .map(|v| [v[0] as f64, v[1] as f64, v[2] as f64])
                .collect();
            let diameter = points
                .iter()
                .flat_map(|a| points.iter().map(move |b| length(sub(*a, *b))))
                .fold(0., f64::max);
            assert!(
                (0.05..0.15).contains(&diameter),
                "dry leaves must remain leaf-sized: {diameter}"
            );
        }
    }
    #[test]
    fn complete_cover_respects_every_small_packet_budget_and_clearings() {
        let eye = [0., crate::terrain::RADIUS + 1.7, 0.];
        let input = json!({"position":eye,"yaw":0.,"pitch":-0.2,"aspect":1.5,"time":3.});
        let view = View::from_input(&input).unwrap();
        let mut ground = GroundCover::default();
        for budget in [0, 1, 2, 37, 256, 1024] {
            let mut out = packet();
            ground.append(&State::default(), &input, &view, 20., budget, &mut out);
            assert!(out.indices.len() / 3 <= budget);
            assert!(out.vertices.iter().flatten().all(|v| v.is_finite()));
            assert!(
                out.indices
                    .iter()
                    .all(|&i| (i as usize) < out.vertices.len())
            );
        }
        let mut state = State::default();
        state.clearings.push((eye, 100.));
        let mut out = packet();
        ground.append(&state, &input, &view, 20., 1024, &mut out);
        assert!(out.indices.is_empty());
    }
}

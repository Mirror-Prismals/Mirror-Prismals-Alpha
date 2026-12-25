//! Metre-based service halls and an acoustic plate room below the theatre.
//! The same openings cut the authored render mesh and the contact/acoustic shell.
use super::*;

pub(crate) const FLOOR_Y: f64 = -6.;
pub(crate) const PLATE_CENTER: V = [22., -4.35, 10.];
pub(crate) const PLATE_SIZE: V = [2., 1., 0.0005];
/// Front radiation points lie outside the steel skin, facing the room microphone.
pub(crate) const PLATE_RADIATORS: [V; 2] = [[21.62, -4.42, 10.02], [22.46, -4.28, 10.02]];
pub(crate) const MICROPHONE_BASE: V = [22., FLOOR_Y, 12.];
pub(crate) const MICROPHONE_CAPSULE: V = [22., FLOOR_Y + 1.55, 12.];

pub(crate) type Bounds = [V; 2];
/// Conservative air clearances in theatre-local metres. Terrain consumes these
/// as authored voids; this is not a replacement ground plane or a terrain edit.
pub(crate) fn excavation_boxes() -> &'static [Bounds] {
    &[
        [[35.6, -6.4, -60.4], [40.4, 3., -35.6]],
        [[35.6, -6.4, -36.4], [40.4, -0.4, 72.4]],
        [[-2.4, -6.4, 67.6], [40.4, -0.4, 72.4]],
        [[-2.4, -6.4, 49.4], [2.4, 6.6, 72.4]],
        [[29.6, -6.4, 10.6], [36.4, -0.4, 15.4]],
        [[13.6, -6.4, 3.6], [30.4, -0.4, 22.4]],
    ]
}
pub(crate) fn contains(point: V) -> bool {
    excavation_boxes().iter().any(|b| (0..3).all(|a| point[a] >= b[0][a] && point[a] <= b[1][a]))
}
pub(crate) fn lamps() -> &'static [V] {
    &[[38., -0.85, -30.], [38., -0.85, -10.], [38., -0.85, 10.],
      [38., -0.85, 30.], [38., -0.85, 50.], [38., -0.85, 68.],
      [18., -0.85, 13.], [26., -0.85, 13.], [16., -0.85, 70.],
      [39.8, 0.4, -54.], [39.8, -2.6, -42.], [1.8, 3.6, 57.], [1.8, 0.6, 63.]]
}
const CUTS: [Bounds; 3] = [
    [[35.8, -6.5, -60.2], [40.2, 2.5, -35.8]],
    [[-2.2, -6.5, 53.8], [2.2, 6.5, 72.2]],
    [[-2.05, 2.9, 49.35], [2.05, 6.5, 50.6]],
];

pub(super) fn floor_opening(p: V) -> bool {
    CUTS[..2].iter().any(|b| p[0] >= b[0][0] && p[0] <= b[1][0] && p[2] >= b[0][2] && p[2] <= b[1][2])
}

/// Clip one polygon to a half-space, interpolating authored UV/color payloads.
fn halfspace<const N: usize>(polygon: &[[f64; N]], axis: usize, edge: f64, sign: f64) -> Vec<[f64; N]> {
    let mut out = Vec::new();
    for i in 0..polygon.len() {
        let a = polygon[i];
        let b = polygon[(i + 1) % polygon.len()];
        let da = (a[axis] - edge) * sign;
        let db = (b[axis] - edge) * sign;
        if da >= 0. { out.push(a); }
        if (da >= 0.) != (db >= 0.) {
            let t = da / (da - db);
            out.push(std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t));
        }
    }
    out
}
fn outside<const N: usize>(triangle: [[f64; N]; 3], bounds: Bounds) -> Vec<[[f64; N]; 3]> {
    // Cheap rejection keeps original uncut vertex bits and ordering intact.
    if (0..3).any(|axis| triangle.iter().all(|p| p[axis] <= bounds[0][axis]) || triangle.iter().all(|p| p[axis] >= bounds[1][axis])) {
        return vec![triangle];
    }
    let mut inside = triangle.to_vec();
    let mut triangles = Vec::new();
    for axis in 0..3 {
        for (edge, sign) in [(bounds[0][axis], 1.), (bounds[1][axis], -1.)] {
            let part = halfspace(&inside, axis, edge, -sign);
            for i in 1..part.len().saturating_sub(1) {
                let t = [part[0], part[i], part[i + 1]];
                let p = t.map(|v| [v[0], v[1], v[2]]);
                if length(crate::audio::cross(sub(p[1], p[0]), sub(p[2], p[0]))) > 1e-10 { triangles.push(t); }
            }
            inside = halfspace(&inside, axis, edge, sign);
            if inside.is_empty() { return triangles; }
        }
    }
    triangles
}

/// The three-metre geological mesh rounds off corners of four-metre halls.
/// Trim only rendering triangles intruding into the authored air volume.
/// This also cuts the stair openings beyond the moving geological patch.
pub(crate) fn trim_earth(triangles: &mut Vec<[[f64;6];3]>) {
    static BOUNDS: std::sync::OnceLock<Vec<Bounds>> = std::sync::OnceLock::new();
    let boxes=BOUNDS.get_or_init(|| {
        let origin=super::foundation_origin();
        excavation_boxes().iter().map(|b|b.map(|p|add(origin,p))).collect()
    });
    let mut fragments=Vec::new();
    triangles.retain(|tri| {
        if tri.iter().all(|p|p[0] < -3.) || tri.iter().all(|p|p[0]>41.)
            || tri.iter().all(|p|p[2]< -61.) || tri.iter().all(|p|p[2]>73.) {return true;}
        let mut parts=None;
        for &bounds in boxes {
            if (0..3).any(|k|tri.iter().all(|p|p[k]<=bounds[0][k]) || tri.iter().all(|p|p[k]>=bounds[1][k])) {continue;}
            let previous=parts.take().unwrap_or_else(||vec![*tri]);
            parts=Some(previous.into_iter().flat_map(|t|outside(t,bounds)).collect::<Vec<_>>());
        }
        if let Some(parts)=parts {fragments.extend(parts);false} else {true}
    });
    triangles.extend(fragments);
}

fn cut_visible(venue: &mut Venue, bounds: Bounds) {
    venue.vertices = venue.vertices.chunks_exact(3).flat_map(|t| {
        outside(std::array::from_fn(|i| t[i].map(f64::from)), bounds).into_iter().flat_map(|t| t.map(|v| v.map(|x| x as f32)))
    }).collect();
}

fn cut(venue: &mut Venue, bounds: Bounds) {
    cut_visible(venue, bounds);
    let mut triangles=Vec::new();let mut materials=Vec::new();
    for (triangle,material) in venue.acoustic_triangles.iter().zip(&venue.acoustic_materials) {
        for clipped in outside(*triangle,bounds) {triangles.push(clipped);materials.push(material.clone());}
    }
    venue.acoustic_triangles=triangles;venue.acoustic_materials=materials;
    let mut solids = Vec::new();
    for original in venue.solids.drain(..) {
        if original.yaw.abs() > 1e-8 { solids.push(original); continue; }
        let mut lo = sub(original.center, mul(original.size, 0.5));
        let mut hi = add(original.center, mul(original.size, 0.5));
        if (0..3).any(|a| hi[a] <= bounds[0][a] || lo[a] >= bounds[1][a]) { solids.push(original); continue; }
        // Six disjoint slabs retain the original volume outside the doorway.
        for a in 0..3 {
            if lo[a] < bounds[0][a] {
                let mut end = hi; end[a] = bounds[0][a];
                solids.push(Solid {center: mul(add(lo, end), 0.5), size: sub(end, lo), yaw: 0.});
                lo[a] = bounds[0][a];
            }
            if hi[a] > bounds[1][a] {
                let mut start = lo; start[a] = bounds[1][a];
                solids.push(Solid {center: mul(add(start, hi), 0.5), size: sub(hi, start), yaw: 0.});
                hi[a] = bounds[1][a];
            }
        }
    }
    venue.solids = solids;
}

fn slab(venue: &mut Venue, min: V, max: V, color: [f32; 3]) {
    venue.box_mesh(mul(add(min, max), 0.5), sub(max, min), color, 0., true);
}
fn beam(venue: &mut Venue, a: V, b: V, width: f64, color: [f32; 3]) {
    let axis = unit(sub(b, a));
    let seed = if axis[1].abs() < 0.9 {[0., 1., 0.]} else {[1., 0., 0.]};
    let u = mul(unit(crate::audio::cross(axis, seed)), width * 0.5);
    let v = mul(unit(crate::audio::cross(axis, u)), width * 0.5);
    let p: [V; 8] = std::array::from_fn(|i| add(if i & 4 == 0 {a} else {b}, add(mul(u, if i & 1 == 0 {-1.} else {1.}), mul(v, if i & 2 == 0 {-1.} else {1.}))));
    for f in [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]] {
        for t in [[0, 1, 2], [0, 2, 3]] { venue.triangle(t.map(|i| p[f[i]]), color, false); }
    }
}
fn stairs(venue: &mut Venue, x: [f64; 2], z: [f64; 2], y: [f64; 2], count: usize) {
    let concrete = [0.34, 0.36, 0.38];
    for i in 0..count {
        let top = y[0] + (y[1] - y[0]) * i as f64 / (count - 1) as f64;
        let za = z[0] + (z[1] - z[0]) * i as f64 / count as f64;
        let zb = z[0] + (z[1] - z[0]) * (i + 1) as f64 / count as f64;
        slab(venue, [x[0], FLOOR_Y - 0.35, za], [x[1], top, zb], concrete);
        // Brass anti-slip edges are independent physical trim, outside acoustics.
        venue.box_mesh([(x[0] + x[1]) * 0.5, top + 0.005, za + 0.025], [x[1] - x[0], 0.01, 0.05], [0.67, 0.51, 0.24], 0., false);
    }
    for side in [x[0] - 0.18, x[1] + 0.18] {
        beam(venue, [side, y[0] + 1.05, z[0]], [side, y[1] + 1.05, z[1]], 0.065, [0.65, 0.52, 0.30]);
        for i in 0..=8 {
            let t = i as f64 / 8.;
            let h = y[0] + (y[1] - y[0]) * t;
            let zz = z[0] + (z[1] - z[0]) * t;
            beam(venue, [side, h, zz], [side, h + 1.05, zz], 0.04, [0.43, 0.44, 0.45]);
        }
    }
}

pub(super) fn install(venue: &mut Venue) {
    for bounds in CUTS { cut(venue, bounds); }
    // The old closed foundation includes several two-sided, textured underside
    // sheets. Retire only those visible sheets over the enclosed basement;
    // they must not compete with its soffit. The ground-level auditorium top
    // and outer circular floor at -0.03, plus the complete contact/acoustic
    // foundation, remain in place.
    for (x,z) in [([36.,40.],[-36.,72.]),([-2.,36.],[68.,72.]),([30.,36.],[11.,15.]),([14.,30.],[4.,22.])] {
        cut_visible(venue,[[x[0],-1.,z[0]],[x[1],-0.05,z[1]]]);
    }
    let visual_start = venue.vertices.len();
    let stone = [0.34, 0.36, 0.38];
    let wall = [0.53, 0.51, 0.46];
    let dark = [0.12, 0.14, 0.15];
    // Long east service hall, transverse rear hall and plate-room connection.
    for (x, z) in [([36., 40.], [-36., 72.]), ([-2., 36.], [68., 72.]), ([30., 36.], [11., 15.]), ([14., 30.], [4., 22.])] {
        slab(venue, [x[0], FLOOR_Y - 0.35, z[0]], [x[1], FLOOR_Y, z[1]], stone);
        // Keep this soffit below the existing foundation underside at -0.6.
        slab(venue, [x[0], -0.75, z[0]], [x[1], -0.65, z[1]], wall);
    }
    // Hall walls deliberately break at each doorway and cross-hall junction.
    for (x, z) in [(35.8, [-36., 11.]), (35.8, [15., 68.]), (40.2, [-60., 72.])] {
        slab(venue, [x - 0.2, FLOOR_Y, z[0]], [x + 0.2, -0.4, z[1]], wall);
    }
    slab(venue, [35.6, FLOOR_Y, -60.], [36., 0.25, -36.], wall);
    slab(venue, [40., -0.4, -60.], [40.4, 0.25, -36.], wall);
    // The end wall stops below the uppermost stair so it never blocks access.
    slab(venue, [-2.4, FLOOR_Y, 67.6], [-2., -0.4, 72.4], wall);
    slab(venue, [-2., FLOOR_Y, 72.], [40.4, -0.4, 72.4], wall);
    slab(venue, [2., FLOOR_Y, 67.6], [36., -0.4, 68.], wall);
    for z in [10.6, 15.] { slab(venue, [30., FLOOR_Y, z], [36., -0.4, z + 0.4], wall); }
    // Quiet steel-plate chamber. Its only door opens into the east hall.
    slab(venue, [13.6, FLOOR_Y, 3.6], [14., -0.4, 22.4], wall);
    slab(venue, [14., FLOOR_Y, 3.6], [30.4, -0.4, 4.], wall);
    slab(venue, [14., FLOOR_Y, 22.], [30.4, -0.4, 22.4], wall);
    for z in [[4., 11.], [15., 22.]] { slab(venue, [30., FLOOR_Y, z[0]], [30.4, -0.4, z[1]], wall); }
    // Stair flights have genuine treads/contact solids instead of a teleport.
    stairs(venue, [36., 40.], [-60., -36.], [0., FLOOR_Y], 33);
    stairs(venue, [-2., 2.], [54., 72.], [3., FLOOR_Y], 49);
    slab(venue, [-2., 2.65, 49.3], [2., 3., 54.], stone);
    // Retaining walls enclose the rear descent but stay clear of the stage door.
    for x in [-2.4, 2.] { slab(venue, [x, FLOOR_Y, 50.6], [x + 0.4, 3.3, 68.], wall); }
    // Recessed service luminaires and cyan route markers use ordinary world
    // materials; no HUD or workstation optical redraw is introduced.
    for z in [-30., -10., 10., 30., 50., 68.] {
        venue.box_mesh([38., -0.82, z], [1.4, 0.1, 0.32], [0.94, 0.85, 0.64], 0., false);
        venue.box_mesh([39.985, -5.35, z], [0.025, 0.1, 2.], [0.22, 0.58, 0.61], 0., false);
    }
    for p in [[18., -0.82, 13.], [26., -0.82, 13.], [16., -0.82, 70.]] { venue.box_mesh(p, [1.6, 0.1, 0.5], [0.94, 0.85, 0.64], 0., false); }
    for &p in &lamps()[9..] {
        venue.box_mesh(p, [0.14, 0.4, 0.28], [0.94, 0.85, 0.64], 0., false);
    }
    // Freestanding two-by-one-metre steel sheet, fine frame, spring mounts,
    // drive puck and lead. Only the sheet/frame volumes enter ray geometry.
    venue.box_mesh(PLATE_CENTER, PLATE_SIZE, [0.59, 0.62, 0.65], 0., true);
    for x in [20.84, 23.16] {
        slab(venue, [x - 0.035, FLOOR_Y, 9.97], [x + 0.035, -3.58, 10.03], dark);
        slab(venue, [x - 0.35, FLOOR_Y, 9.65], [x + 0.35, FLOOR_Y + 0.065, 10.35], dark);
    }
    for y in [-4.98, -3.72] { slab(venue, [20.8, y - 0.035, 9.965], [23.2, y + 0.035, 10.035], dark); }
    for x in [21., 23.] { for y in [-4.85, -3.85] { beam(venue, [x, y, 10.], [x + if x < 22. {-0.16} else {0.16}, y + if y < -4.3 {-0.13} else {0.13}, 10.], 0.017, [0.75, 0.69, 0.48]); } }
    venue.box_mesh([21.834, -4.469, 9.97], [0.11, 0.11, 0.045], [0.17, 0.18, 0.19], 0., false);
    beam(venue, [21.834, -4.469, 9.93], [21.46, -5.9, 9.8], 0.012, [0.06, 0.07, 0.07]);
    // Wall-mounted wireless send/return unit and small meters beside the door.
    venue.box_mesh([29.75, -4.4, 17.], [0.45, 0.9, 0.3], dark, 0., false);
    for y in [-4.2, -4.5] { venue.box_mesh([29.75, y, 17.16], [0.26, 0.06, 0.015], [0.22, 0.62, 0.57], 0., false); }
    // Keep the native contact/acoustic shell above; only replace its old
    // primitive appearance with the independently authored Blender asset.
    static VISUAL: std::sync::OnceLock<Vec<[f32;7]>> = std::sync::OnceLock::new();
    let visual = VISUAL.get_or_init(|| {
        let data: serde_json::Value = serde_json::from_str(include_str!("../Procedures/Assets/Theatre/basement_visual.json")).expect("Blender basement asset");
        assert_eq!(data["schema_version"], 1);
        let mut rows: Vec<[f32;7]> = serde_json::from_value(data["vertices"].clone()).expect("basement visual vertices");
        let surfaces:Vec<[f32;3]>=serde_json::from_value(data["object_surfaces"].clone()).expect("basement image coordinates");
        assert_eq!(surfaces.len(),rows.len());
        for (row,surface) in rows.iter_mut().zip(surfaces) {
            assert!(surface.iter().all(|x|x.is_finite()));
            if surface[2]!=0. {assert!(crate::scene_assets::is_object_surface(surface[2]));row[3]=surface[0];row[4]=surface[1];row[5]=1.;row[6]=surface[2];}
        }
        assert!(!rows.is_empty() && rows.len() % 3 == 0 && rows.len() <= 90000);
        assert!(rows.iter().flatten().all(|v|v.is_finite()));
        rows
    });
    venue.vertices.truncate(visual_start);
    venue.vertices.extend_from_slice(visual);
    venue.revision = venue.revision.wrapping_add(1);
}

#[cfg(test)]
mod tests {
    use super::*;
    fn venue() -> Venue { load(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap() }
    fn walk(v: &Venue, mut p: V, d: V, steps: usize) -> V {
        for _ in 0..steps { p = v.resolve_body(p, add(p, d), 2.).0; }
        p
    }
    #[test]
    fn basement_earth_cannot_bridge_stairs_or_cut_through_halls() {
        let origin=super::super::foundation_origin();
        for (x,y,z) in [(38.,-2.,-48.),(38.,-5.9,0.),(22.,-4.,12.),(0.,-1.,62.)] {
            let point=|dx:f64,dz:f64|[x+dx,origin[1]+y,z+dz,1.,1.,1.];
            let mut tris=vec![[point(-12.,-1.),point(12.,-1.),point(0.,2.)]];
            trim_earth(&mut tris);
            assert!(!tris.is_empty());
            for tri in tris {
                let center:V=std::array::from_fn(|k|(tri[0][k]+tri[1][k]+tri[2][k])/3.);
                assert!(crate::terrain::theatre_void::distance(center)<1e-6);
            }
        }
    }
    #[test]
    fn basement_stairs_reach_both_existing_theatre_levels() {
        let v = venue();
        let mut p = [0., 8., -52.];
        p = walk(&v, p, [0., -0.06, -0.1], 120);
        p = walk(&v, p, [0.1, -0.06, 0.], 380);
        p = walk(&v, p, [0., -0.06, 0.1], 40);
        assert!((p[0] - 38.).abs() < 0.01 && (p[2] + 60.).abs() < 0.01, "FOH connects to stair entrance: {p:?}");
        p = walk(&v, p, [0., -0.06, 0.1], 245);
        assert!(p[2] > -35.6 && (p[1] + 4.).abs() < 0.03, "lobby descent: {p:?}");
        p = walk(&v, p, [0., -0.03, -0.1], 245);
        assert!(p[2] <= -59.8 && (p[1] - 2.).abs() < 0.03, "lobby return: {p:?}");
        p = [0., 5., 45.];
        p = walk(&v, p, [0., -0.08, 0.1], 280);
        assert!(p[2] > 71.6 && (p[1] + 4.).abs() < 0.22, "backstage descent: {p:?}");
        p = walk(&v, p, [0., -0.03, -0.1], 280);
        assert!(p[2] < 45.5 && (p[1] - 5.).abs() < 0.12, "backstage return: {p:?}");
    }
    #[test]
    fn basement_halls_connect_plate_room_and_keep_walls_solid() {
        let v = venue();
        let mut p = [38., -4., -35.5];
        p = walk(&v, p, [0., -0.03, 0.1], 485);
        p = walk(&v, p, [-0.1, -0.03, 0.], 155);
        assert!(p[0] < 23. && (p[1] + 4.).abs() < 0.01, "plate-room door: {p:?}");
        p = walk(&v, p, [-0.1, -0.03, 0.], 130);
        assert!(p[0] >= 14.3, "room exterior wall leaks: {p:?}");
        assert!(v.trace_local(MICROPHONE_CAPSULE, [0., 0., -1.], 10.).is_some_and(|h| (h.distance - 1.99975).abs() < 0.001));
        assert!(v.wall_distance([20., -4., 2.], [20., -4., 5.], 5.) > 0.35);
        let ceiling=v.trace_local(MICROPHONE_CAPSULE,[0.,1.,0.],6.).unwrap();
        assert!((ceiling.position[1]+0.75).abs()<1e-6,"plate-room soffit must stay below the old foundation: {:?}",ceiling.position);
    }
    #[test]
    fn plate_geometry_and_terrain_voids_share_metric_locations() {
        for p in [MICROPHONE_BASE, MICROPHONE_CAPSULE, PLATE_CENTER, [38., -4., 50.], [0., -3., 64.]] {
            assert!(excavation_boxes().iter().any(|b| (0..3).all(|i| p[i] >= b[0][i] && p[i] <= b[1][i])), "missing excavation at {p:?}");
        }
        assert!(PLATE_RADIATORS.iter().all(|p| p[2] > PLATE_CENTER[2] + PLATE_SIZE[2] * 0.5));
        assert!(length(sub(sub(MICROPHONE_CAPSULE, MICROPHONE_BASE), [0., 1.55, 0.])) < 1e-12);
    }
}

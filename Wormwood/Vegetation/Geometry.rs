//! Indexed local geometry shared by native vegetation backends. Leaf materials
//! retain normals/UVs/thickness; RGB conversion is only a compatibility fallback.
use super::{Tree, math::*, profiles::Profile};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Detail {
    Near,
    Middle,
    Far,
}
#[derive(Clone, Copy, Debug)]
pub struct Vertex {
    pub position: V,
    pub normal: V,
    pub uv: [f32; 2],
    pub color: [f32; 3],
    /// 0=bark, 1=leaf, 2=broadleaf spray, 3/4=needles; 6=whole-tree baked image in Forest.
    pub material: u32,
    /// Kind 2 stores visual leaf cover; its physical transmission is .42.
    pub transmission: f32,
    /// Kinds 2..4 store stable mask seeds; physical roughness is .56/.60.
    pub roughness: f32,
    pub occlusion: f32,
    pub branch_id: u32,
}
#[derive(Default, Clone)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}
impl Mesh {
    fn tri(&mut self, a: Vertex, b: Vertex, c: Vertex) {
        let i = self.vertices.len() as u32;
        self.vertices.extend([a, b, c]);
        self.indices.extend([i, i + 1, i + 2]);
    }
    pub fn triangles(&self) -> usize {
        self.indices.len() / 3
    }
}
fn vertex(
    position: V,
    normal: V,
    uv: [f32; 2],
    color: [f32; 3],
    material: u32,
    profile: Profile,
    occlusion: f32,
    branch_id: u32,
) -> Vertex {
    Vertex {
        position,
        normal,
        uv,
        color,
        material,
        transmission: if material == 0 {
            0.
        } else {
            profile.transmission
        },
        roughness: if material == 0 {
            profile.roughness
        } else {
            0.63
        },
        occlusion,
        branch_id,
    }
}

fn leaf_normal(
    normal: V,
    axis: V,
    across: V,
    length: f64,
    width: f64,
    curl: f64,
    u: f64,
    v: f64,
) -> V {
    // Differentiate in physical metres along each axis, including aspect ratio.
    unit(sub(
        normal,
        add(
            mul(axis, curl * (u - 0.5) * 4.),
            mul(across, curl * length / width * v * 0.7),
        ),
    ))
}

pub fn build(tree: &Tree, profile: Profile, detail: Detail, time: f64) -> Mesh {
    build_seasonal(tree, profile, detail, time, 1.)
}
pub fn build_seasonal(
    tree: &Tree,
    profile: Profile,
    detail: Detail,
    time: f64,
    cover: f64,
) -> Mesh {
    if profile.name == "eastern_white_pine" || profile.name == "eastern_hemlock" {
        return build_cluster_canopy(tree, profile, detail, time, cover);
    }
    build_broadleaf_canopy(tree, profile, detail, time, cover)
}

fn build_cluster_canopy(
    tree: &Tree,
    profile: Profile,
    detail: Detail,
    time: f64,
    cover: f64,
) -> Mesh {
    let mut mesh = Mesh::default();
    let evergreen = profile.name == "eastern_white_pine" || profile.name == "eastern_hemlock";
    for branch in &tree.branches {
        if detail == Detail::Far && branch.order > 1 {
            continue;
        }
        let sides = match detail {
            Detail::Near => {
                if branch.order == 0 {
                    12
                } else {
                    8
                }
            }
            Detail::Middle => {
                if branch.order == 0 {
                    8
                } else {
                    5
                }
            }
            Detail::Far => 4,
        };
        // The living graph remains the physical authority. Extra rings smooth
        // its taper and root flare without relocating an endpoint or perch.
        let steps = if detail == Detail::Near && branch.order == 0 {
            3
        } else {
            1
        };
        let root = branch.parent.is_none();
        tube(
            &mut mesh,
            tree,
            profile,
            branch.start,
            branch.end,
            branch.radius * if root { 1.30 } else { 1. },
            branch.radius * if branch.order == 0 { 0.77 } else { 0.36 },
            sides,
            steps,
            branch.id,
            time,
        );
    }
    for (branch, subdivision) in leaf_branches(tree, profile) {
        if subdivision && detail != Detail::Far {
            tube(
                &mut mesh,
                tree,
                profile,
                branch.start,
                branch.end,
                branch.radius,
                0.0015,
                if detail == Detail::Near { 4 } else { 3 },
                1,
                branch.id,
                time,
            );
        }
        let seed = hash(tree.site.id ^ branch.id as u64 * 7919);
        let seed = hash(
            seed ^ branch.start[0].to_bits()
                ^ branch.start[1].to_bits().rotate_left(17)
                ^ branch.start[2].to_bits().rotate_left(31),
        );
        let shoots = if evergreen { 7 } else { 4 };
        for i in 0..shoots {
            let mut shoot = Shoot::new(tree, &branch, seed, i, shoots, evergreen);
            if profile.name == "eastern_hemlock" {
                let length = length(sub(shoot.tip, shoot.root));
                shoot.direction = unit(add(shoot.direction, [0., -0.28, 0.]));
                shoot.tip = add(shoot.root, mul(shoot.direction, length));
            }
            // Secondary wood remains after deciduous leaf fall, and belongs to
            // its parent branch for cutting, wind and saved damage identity.
            if detail != Detail::Far {
                tube(
                    &mut mesh,
                    tree,
                    profile,
                    shoot.root,
                    shoot.tip,
                    (branch.radius * 0.11).clamp(0.002, 0.011),
                    0.001,
                    if detail == Detail::Near { 4 } else { 3 },
                    1,
                    branch.id,
                    time,
                );
            }
            let color = profile
                .leaf_color
                .map(|c| c * (0.89 + 0.20 * random(shoot.seed, 7) as f32));
            let occlusion = (0.45 + 0.42 * (shoot.tip[1] / tree.height).clamp(0., 1.)) as f32;
            // A stable, compact volume replaces the old several-metre sheets.
            // The same shoot volumes survive the Near/Middle handover; detailed
            // leaves supply the silhouette and attached stems up close.
            let clusters = if detail == Detail::Far { 2 } else { 3 };
            for cluster in 0..clusters {
                let id = hash(shoot.seed ^ (cluster as u64 + 1) * 104729);
                if random(id, 909) >= cover {
                    continue;
                }
                let t = if clusters == 2 {
                    0.32 + cluster as f64 * 0.50
                } else {
                    0.22 + cluster as f64 * 0.33
                };
                let centre = add(shoot.root, mul(sub(shoot.tip, shoot.root), t));
                let size = length(sub(shoot.tip, shoot.root))
                    * if detail == Detail::Far { 1.12 } else { 0.84 };
                for plane in 0..3 {
                    let angle = random(id, 13) * std::f64::consts::TAU
                        + plane as f64 * std::f64::consts::TAU / 3.;
                    let normal = unit([
                        angle.cos() * 0.77,
                        0.44 + random(id, 21 + plane) * 0.50,
                        angle.sin() * 0.77,
                    ]);
                    let axis = unit(sub(
                        shoot.direction,
                        mul(normal, dot(shoot.direction, normal)),
                    ));
                    let across = unit(cross(normal, axis));
                    let material = if evergreen {
                        if profile.name == "eastern_white_pine" {
                            3
                        } else {
                            4
                        }
                    } else {
                        2
                    };
                    let start = mesh.vertices.len();
                    spray(
                        &mut mesh,
                        tree,
                        profile,
                        centre,
                        axis,
                        across,
                        normal,
                        size,
                        size * if evergreen { 0.64 } else { 0.88 },
                        color,
                        material,
                        occlusion,
                        branch.id,
                        time,
                        detail,
                    );
                    for vertex in &mut mesh.vertices[start..] {
                        vertex.roughness = (0.25 + random(id, 45 + plane) * 0.60) as f32;
                    }
                }
            }
            if detail != Detail::Near || evergreen {
                continue;
            }
            for leaf in 0..6 {
                let id = hash(shoot.seed ^ (leaf as u64 + 1) * 982451653);
                let (stem, base, axis, normal) = shoot.leaf_attachment(leaf, 6, profile);
                // Petioles end exactly at u=0 of their leaf. No leaf is placed
                // by a random displacement in empty space around the crown.
                petiole(
                    &mut mesh, tree, profile, stem, base, normal, branch.id, time,
                );
                if random(id, 909) >= cover {
                    continue;
                }
                leaf_mesh(
                    &mut mesh,
                    tree,
                    profile,
                    base,
                    axis,
                    normal,
                    profile.leaf_length * (0.80 + random(id, 17) * 0.48),
                    profile.leaf_width * (0.82 + random(id, 18) * 0.36),
                    color,
                    occlusion,
                    branch.id,
                    time,
                );
            }
        }
    }
    mesh
}

#[derive(Clone, Copy)]
struct Twig {
    start: V,
    control: V,
    end: V,
    radius: f64,
    id: u32,
    seed: u64,
    depth: u8,
    leafy: bool,
}
impl Twig {
    fn point(self, t: f64) -> V {
        add(
            add(
                mul(self.start, (1. - t) * (1. - t)),
                mul(self.control, 2. * t * (1. - t)),
            ),
            mul(self.end, t * t),
        )
    }
    fn tangent(self, t: f64) -> V {
        unit(add(
            mul(sub(self.control, self.start), 1. - t),
            mul(sub(self.end, self.control), t),
        ))
    }
}

/// Crown attractors are independent of the coarse gameplay branch layout.
/// Growing toward them gives overlapping foliage throughout a crown rather
/// than one repeated ball at the end of every structural limb.
fn broadleaf_twigs(tree: &Tree, profile: Profile) -> Vec<Twig> {
    use super::{PlantState, branch_graph::Branch};
    use std::collections::BTreeSet;
    if tree.branches.is_empty() {
        return Vec::new();
    }
    // Use the complete identity graph for ownership even after a branch is cut.
    // Surviving branches must not inherit a removed neighbour's foliage.
    let reference = Tree::generate(
        tree.site,
        &PlantState {
            age_years: 60.,
            alive: true,
            broken_branches: BTreeSet::new(),
            vacant_years: 0.,
            generation: 0,
        },
        profile,
    );
    let scale = tree.height / reference.height.max(0.001);
    let reference: Vec<Branch> = reference
        .branches
        .into_iter()
        .map(|mut b| {
            b.start = mul(b.start, scale);
            b.end = mul(b.end, scale);
            b.radius *= scale;
            b
        })
        .collect();
    #[derive(Clone, Copy)]
    struct Attraction {
        p: V,
        owner: u32,
        seed: u64,
    }
    #[derive(Clone, Copy)]
    struct Node {
        p: V,
        parent: Option<usize>,
        owner: u32,
        depth: u8,
    }
    let distance_to_branch = |p: V, b: &Branch| {
        let d = sub(b.end, b.start);
        let t = (dot(sub(p, b.start), d) / dot(d, d).max(1e-9)).clamp(0., 1.);
        dot(
            sub(p, add(b.start, mul(d, t))),
            sub(p, add(b.start, mul(d, t))),
        )
    };
    let leaf_density = (0.15 / profile.leaf_length).clamp(0.85, 1.30);
    let count = (tree.height * tree.height * 1.8 * leaf_density)
        .round()
        .clamp(384., 640.) as usize;
    let centre = tree.height
        * if profile.name == "white_oak" {
            0.69
        } else {
            0.72
        };
    let half_height = tree.height
        * if profile.name == "white_oak" {
            0.32
        } else {
            0.30
        };
    let width = tree.crown_radius;
    let sx = 0.87 + random(tree.site.id, 171) * 0.23;
    let sz = 0.87 + random(tree.site.id, 172) * 0.23;
    let angle = random(tree.site.id, 18) * std::f64::consts::TAU;
    let mut attractors = Vec::with_capacity(count);
    let limbs: Vec<_> = reference.iter().filter(|b| b.order > 0).collect();
    for i in 0..count {
        let seed = hash(tree.site.id ^ (i as u64 + 1) * 982451653);
        let z = random(seed, 1) * 2. - 1.;
        let theta = random(seed, 2) * std::f64::consts::TAU;
        let radial = random(seed, 3).cbrt();
        let planar = (1. - z * z).sqrt();
        let x = radial * planar * theta.cos() * width * sx;
        let zz = radial * planar * theta.sin() * width * sz;
        let mut p = [
            x * angle.cos() - zz * angle.sin(),
            centre + z * radial * half_height,
            x * angle.sin() + zz * angle.cos(),
        ];
        // The central volume supplies continuity; limb-neighbourhood samples
        // also clothe long, asymmetric authored branches outside that volume.
        // This follows the actual architecture without allocating a ball to
        // each endpoint or forcing every species into the same oval shell.
        if i % 3 == 0 {
            let b = limbs[(i / 3) % limbs.len()];
            let t = 0.30 + random(seed, 11) * 0.78;
            let anchor = add(b.start, mul(sub(b.end, b.start), t));
            let spread = tree.height * 0.055;
            p = add(
                anchor,
                [
                    radial * planar * theta.cos() * spread,
                    z * radial * spread,
                    radial * planar * theta.sin() * spread,
                ],
            );
        }
        let owner = reference
            .iter()
            .min_by(|a, b| distance_to_branch(p, a).total_cmp(&distance_to_branch(p, b)))
            .unwrap()
            .id;
        attractors.push(Attraction { p, owner, seed });
    }
    let mut nodes = Vec::<Node>::new();
    for b in &reference {
        for t in [0.35, 0.70, 1.] {
            nodes.push(Node {
                p: add(b.start, mul(sub(b.end, b.start), t)),
                parent: None,
                owner: b.id,
                depth: 0,
            });
        }
    }
    let root_count = nodes.len();
    let step = tree.height * 0.029;
    let nearest = |p: V, owner: u32, nodes: &[Node]| -> usize {
        nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.owner == owner)
            .min_by(|(_, a), (_, b)| {
                dot(sub(p, a.p), sub(p, a.p)).total_cmp(&dot(sub(p, b.p), sub(p, b.p)))
            })
            .unwrap()
            .0
    };
    for _ in 0..13 {
        let mut sum = vec![[0.; 3]; nodes.len()];
        let mut counts = vec![0usize; nodes.len()];
        for a in &attractors {
            let n = nearest(a.p, a.owner, &nodes);
            let d = sub(a.p, nodes[n].p);
            if length(d) > step * 0.62 {
                sum[n] = add(sum[n], unit(d));
                counts[n] += 1;
            }
        }
        let previous = nodes.len();
        for n in 0..previous {
            if counts[n] == 0 || nodes.len() >= root_count + count {
                continue;
            }
            let p = add(nodes[n].p, mul(unit(sum[n]), step));
            if nodes
                .iter()
                .any(|other| other.owner == nodes[n].owner && length(sub(other.p, p)) < step * 0.20)
            {
                continue;
            }
            nodes.push(Node {
                p,
                parent: Some(n),
                owner: nodes[n].owner,
                depth: nodes[n].depth + 1,
            });
        }
        if nodes.len() == previous {
            break;
        }
    }
    let targets: Vec<_> = attractors
        .iter()
        .map(|a| nearest(a.p, a.owner, &nodes))
        .collect();
    let mut load = vec![0usize; nodes.len()];
    for &n in &targets {
        load[n] += 1;
    }
    for i in (0..nodes.len()).rev() {
        if let Some(parent) = nodes[i].parent {
            load[parent] += load[i];
        }
    }
    let alive = |owner: u32| tree.branches.iter().any(|b| b.id == owner);
    let mut out = Vec::new();
    let mut make = |start: V, end: V, radius: f64, id: u32, seed: u64, depth: u8, leafy: bool| {
        let direction = unit(sub(end, start));
        let (a, b) = basis(direction);
        let len = length(sub(end, start));
        let bow = add(
            mul(a, (random(seed, 4) - 0.5) * len * 0.16),
            mul(b, (random(seed, 5) - 0.5) * len * 0.16),
        );
        out.push(Twig {
            start,
            control: add(mul(add(start, end), 0.5), bow),
            end,
            radius,
            id,
            seed,
            depth,
            leafy,
        });
    };
    for (i, n) in nodes.iter().enumerate() {
        let Some(parent) = n.parent else {
            continue;
        };
        if load[i] == 0 || !alive(n.owner) {
            continue;
        }
        let radius = (0.0018 * (load[i] as f64).sqrt() + 0.0015) * tree.height / 20.;
        make(
            nodes[parent].p,
            n.p,
            radius.min(tree.height * 0.002),
            n.owner,
            hash(tree.site.id ^ i as u64 * 32452843),
            n.depth - 1,
            false,
        );
    }
    for (i, a) in attractors.iter().enumerate() {
        if !alive(a.owner) {
            continue;
        }
        let n = nodes[targets[i]];
        let mut end = a.p;
        if length(sub(end, n.p)) < 0.04 {
            end = add(end, [0.04, 0.015, 0.]);
        }
        make(
            n.p,
            end,
            tree.height * 0.00013,
            a.owner,
            a.seed,
            n.depth,
            true,
        );
    }
    out
}

fn twig_tube(
    mesh: &mut Mesh,
    tree: &Tree,
    profile: Profile,
    twig: Twig,
    detail: Detail,
    time: f64,
) {
    let sides = if detail == Detail::Near { 4 } else { 3 };
    let steps = if detail == Detail::Near { 2 } else { 1 };
    curved_tube(
        mesh,
        tree,
        profile,
        twig,
        time,
        sides,
        steps,
        twig.radius * 0.52,
    );
}

fn curved_tube(
    mesh: &mut Mesh,
    tree: &Tree,
    profile: Profile,
    twig: Twig,
    time: f64,
    sides: usize,
    steps: usize,
    end_radius: f64,
) {
    let first = mesh.vertices.len() as u32;
    let (reference, _) = basis(twig.tangent(0.));
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        let p = twig.point(t);
        let tangent = twig.tangent(t);
        let side = unit(sub(reference, mul(tangent, dot(reference, tangent))));
        let up = cross(tangent, side);
        let r = twig.radius + (end_radius - twig.radius) * t;
        for j in 0..=sides {
            let u = j as f64 / sides as f64;
            let a = u * std::f64::consts::TAU;
            let n = add(mul(side, a.cos()), mul(up, a.sin()));
            let p = add(p, mul(n, r));
            mesh.vertices.push(vertex(
                tree.wind(p, time),
                n,
                [u as f32, (t * length(sub(twig.end, twig.start))) as f32],
                profile.bark_color,
                0,
                profile,
                0.77,
                twig.id,
            ));
        }
    }
    let stride = (sides + 1) as u32;
    for i in 0..steps as u32 {
        for j in 0..sides as u32 {
            let a = first + i * stride + j;
            mesh.indices
                .extend([a, a + 1, a + stride + 1, a, a + stride + 1, a + stride]);
        }
    }
}

fn structural_branch(
    mesh: &mut Mesh,
    tree: &Tree,
    profile: Profile,
    b: &super::branch_graph::Branch,
    twigs: &[Twig],
    detail: Detail,
    time: f64,
) {
    let delta = sub(b.end, b.start);
    let length2 = dot(delta, delta).max(1e-9);
    let mut knots = vec![0., 1.];
    for point in tree
        .branches
        .iter()
        .filter(|c| c.parent == Some(b.id))
        .map(|c| c.start)
        .chain(
            twigs
                .iter()
                .filter(|t| t.id == b.id && t.depth == 0)
                .map(|t| t.start),
        )
    {
        let t = (dot(sub(point, b.start), delta) / length2).clamp(0., 1.);
        if length(sub(point, add(b.start, mul(delta, t)))) < 0.01 {
            knots.push(t);
        }
    }
    knots.sort_by(f64::total_cmp);
    knots.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    let sides = if detail == Detail::Near {
        if b.order == 0 { 12 } else { 7 }
    } else {
        4
    };
    let start_radius = b.radius * (if b.parent.is_none() { 1.25 } else { 1. });
    let end_radius = b.radius * (if b.order == 0 { 0.77 } else { 0.36 });
    let (side, up) = basis(unit(delta));
    for (i, part) in knots.windows(2).enumerate() {
        let a = add(b.start, mul(delta, part[0]));
        let z = add(b.start, mul(delta, part[1]));
        let seed = hash(tree.site.id ^ b.id as u64 * 104729 ^ i as u64 * 7919);
        let bend = length(sub(z, a)) * if b.order == 0 { 0.022 } else { 0.09 };
        let bow = add(
            mul(side, (random(seed, 1) - 0.5) * bend),
            mul(up, (random(seed, 2) - 0.5) * bend),
        );
        let control = add(mul(add(a, z), 0.5), bow);
        let radius = start_radius + (end_radius - start_radius) * part[0];
        let last = start_radius + (end_radius - start_radius) * part[1];
        curved_tube(
            mesh,
            tree,
            profile,
            Twig {
                start: a,
                control,
                end: z,
                radius,
                id: b.id,
                seed,
                depth: 0,
                leafy: false,
            },
            time,
            sides,
            if detail == Detail::Near { 2 } else { 1 },
            last,
        );
    }
}

fn leaf_polygon(
    mesh: &mut Mesh,
    tree: &Tree,
    profile: Profile,
    base: V,
    axis: V,
    normal: V,
    len: f64,
    width: f64,
    color: [f32; 3],
    occlusion: f32,
    id: u32,
    time: f64,
    detail: Detail,
    seed: u64,
) {
    if detail == Detail::Near && seed % 6 == 0 {
        leaf_mesh(
            mesh, tree, profile, base, axis, normal, len, width, color, occlusion, id, time,
        );
        return;
    }
    let across = unit(cross(normal, axis));
    let make = |u: f64, v: f64| {
        let bend = profile.leaf_curl * len * (2. * (u - 0.5).powi(2) - 0.5 + v * v * 0.35);
        let p = add(
            base,
            add(
                add(mul(axis, u * len), mul(across, v * width)),
                mul(normal, bend),
            ),
        );
        vertex(
            tree.wind(p, time),
            leaf_normal(normal, axis, across, len, width, profile.leaf_curl, u, v),
            [u as f32, (v + 0.5) as f32],
            color,
            1,
            profile,
            occlusion,
            id,
        )
    };
    let first = mesh.vertices.len() as u32;
    if detail == Detail::Near {
        mesh.vertices.extend([
            make(0., 0.),
            make(0.30, -0.43),
            make(0.72, -0.42),
            make(1., 0.),
            make(0.72, 0.42),
            make(0.30, 0.43),
        ]);
        for tri in [[0, 1, 5], [1, 2, 5], [2, 4, 5], [2, 3, 4]] {
            mesh.indices.extend(tri.map(|i| i + first));
        }
    } else {
        mesh.vertices.extend([
            make(0., 0.),
            make(0.52, -0.47),
            make(1., 0.),
            make(0.52, 0.47),
        ]);
        mesh.indices
            .extend([first, first + 1, first + 2, first, first + 2, first + 3]);
    }
}

fn build_broadleaf_canopy(
    tree: &Tree,
    profile: Profile,
    detail: Detail,
    time: f64,
    cover: f64,
) -> Mesh {
    let mut mesh = Mesh::default();
    let twigs = broadleaf_twigs(tree, profile);
    for b in &tree.branches {
        if detail == Detail::Far && b.order > 1 {
            continue;
        }
        structural_branch(&mut mesh, tree, profile, b, &twigs, detail, time);
    }
    for twig in twigs {
        if (detail == Detail::Near)
            || (detail == Detail::Middle && !twig.leafy && twig.radius > tree.height * 0.00025)
            || (detail == Detail::Far && !twig.leafy && twig.depth < 2)
        {
            twig_tube(&mut mesh, tree, profile, twig, detail, time);
        }
        if !twig.leafy {
            continue;
        }
        // Hundreds of small leaf-bearing twig volumes carry subpixel canopy
        // density. Their seed and orientation are individual; no whole-crown
        // sheets or repeated three-tier puffs are used for hardwoods.
        if cover > 0. {
            let centre = twig.end;
            let tangent = twig.tangent(0.85);
            let (side, up) = basis(tangent);
            let size = (profile.leaf_length * 4.0 + tree.height * 0.022)
                * (0.82 + random(twig.seed, 400) * 0.30);
            let angle = random(twig.seed, 408) * std::f64::consts::TAU;
            for plane in 0..3 {
                let a = angle + plane as f64 * std::f64::consts::TAU / 3.;
                let normal = unit(add(
                    add(mul(side, a.cos()), mul(up, a.sin())),
                    mul(tangent, 0.22),
                ));
                let axis = unit(sub(tangent, mul(normal, dot(normal, tangent))));
                let across = unit(cross(normal, axis));
                let start = mesh.vertices.len();
                let color = profile
                    .leaf_color
                    .map(|c| c * (0.88 + random(twig.seed, 401 + plane) as f32 * 0.22));
                spray(
                    &mut mesh,
                    tree,
                    profile,
                    centre,
                    axis,
                    across,
                    normal,
                    size,
                    size * (0.75 + random(twig.seed, 405) * 0.25),
                    color,
                    2,
                    0.72,
                    twig.id,
                    time,
                    detail,
                );
                let phase = (0.25 + random(twig.seed, 411 + plane) * 0.60) as f32;
                for vertex in &mut mesh.vertices[start..] {
                    vertex.roughness = phase;
                    vertex.transmission = cover as f32;
                }
            }
        }
        let count = if detail == Detail::Far { 2 } else { 6 };
        for i in 0..count {
            let seed = hash(twig.seed ^ (i + 1) * 982451653);
            let t = 0.55 + 0.45 * (i as f64 + 0.5) / count as f64;
            let stem = twig.point(t);
            let tangent = twig.tangent(t);
            let (side, up) = basis(tangent);
            let paired = matches!(profile.name, "red_maple" | "sugar_maple");
            let angle = random(twig.seed, 66) * std::f64::consts::TAU
                + if paired {
                    (i % 2) as f64 * std::f64::consts::PI + (i / 2) as f64 * 0.62
                } else {
                    i as f64 * 2.39996323
                };
            let radial = add(mul(side, angle.cos()), mul(up, angle.sin()));
            let axis = unit(add(
                add(mul(radial, 0.88), mul(tangent, 0.35)),
                [0., 0.08, 0.],
            ));
            let mut normal = unit(sub([0., 1., 0.], mul(axis, axis[1])));
            normal = unit(add(
                normal,
                mul(unit(cross(axis, normal)), (random(seed, 8) - 0.5) * 0.75),
            ));
            let base = add(
                stem,
                mul(axis, profile.leaf_length * (0.16 + random(seed, 4) * 0.12)),
            );
            if detail == Detail::Near {
                petiole(&mut mesh, tree, profile, stem, base, normal, twig.id, time);
            }
            if random(seed, 909) >= cover {
                continue;
            }
            let color = profile
                .leaf_color
                .map(|c| c * (0.82 + random(seed, 7) as f32 * 0.30));
            let radius =
                (stem[0] * stem[0] + stem[2] * stem[2]).sqrt() / tree.crown_radius.max(0.1);
            let occlusion = (0.48
                + 0.22 * radius.min(1.)
                + 0.12 * (stem[1] / tree.height).clamp(0., 1.)) as f32;
            leaf_polygon(
                &mut mesh,
                tree,
                profile,
                base,
                axis,
                normal,
                profile.leaf_length * (0.80 + random(seed, 9) * 0.55),
                profile.leaf_width * (0.84 + random(seed, 10) * 0.36),
                color,
                occlusion,
                twig.id,
                time,
                detail,
                seed,
            );
        }
    }
    mesh
}

/// Add the smaller, connected boughs which the gameplay-sized branch graph
/// intentionally omits. These are not independent plants or physics bodies:
/// their wood/leaves retain the original limb's identity and disappear with it.
fn leaf_branches(tree: &Tree, profile: Profile) -> Vec<(super::branch_graph::Branch, bool)> {
    use super::branch_graph::Branch;
    let mut out: Vec<_> = tree
        .branches
        .iter()
        .filter(|b| b.order == 2)
        .cloned()
        .map(|b| (b, false))
        .collect();
    if profile.name == "eastern_white_pine" || profile.name == "eastern_hemlock" {
        return out;
    }
    for branch in tree.branches.iter().filter(|b| b.order == 1) {
        let delta = sub(branch.end, branch.start);
        let tangent = unit(delta);
        let across = unit(cross(tangent, [0., 1., 0.]));
        for node in 0..3 {
            for side in [-1., 1.] {
                let seed = hash(
                    tree.site.id
                        ^ (branch.id as u64 * 104729)
                        ^ (node as u64 * 7919)
                        ^ u64::from(side > 0.),
                );
                let t = 0.23 + node as f64 * 0.28 + (random(seed, 1) - 0.5) * 0.08;
                let start = add(branch.start, mul(delta, t));
                let axis = unit(add(
                    add(mul(tangent, 0.30), mul(across, side)),
                    // Lateral hardwood boughs spread and droop at the outer
                    // crown. Giving every one a positive rise produces tiers
                    // of upright candles even on a spreading oak.
                    [
                        0.,
                        profile.branch_rise * 0.20 + (random(seed, 6) - 0.5) * 0.75
                            - node as f64 * 0.10,
                        0.,
                    ],
                ));
                let reach = tree.height * 0.095 * (0.85 + random(seed, 2) * 0.30) * (1. - t * 0.25);
                out.push((
                    Branch {
                        id: branch.id,
                        parent: Some(branch.id),
                        start,
                        end: add(start, mul(axis, reach)),
                        radius: (branch.radius * 0.14).clamp(0.006, 0.026),
                        order: 2,
                    },
                    true,
                ));
            }
        }
    }
    // The leader has living crown shoots as well. Keeping its last third bare
    // makes an otherwise full crown read as a pole sticking out of a shrub.
    for branch in tree
        .branches
        .iter()
        .filter(|b| b.order == 0 && b.end[1] > tree.height * 0.72)
    {
        let start = add(branch.start, mul(sub(branch.end, branch.start), 0.62));
        for side in 0..3 {
            let seed = hash(tree.site.id ^ branch.id as u64 * 32452843 ^ side);
            let angle = random(seed, 11) * std::f64::consts::TAU;
            let dome = (1. - ((start[1] / tree.height - 0.72) / 0.38).powi(2))
                .max(0.25)
                .sqrt();
            let reach = tree.height * 0.13 * dome * (0.80 + random(seed, 12) * 0.35);
            let delta = [
                angle.cos() * reach,
                tree.height * (0.01 + random(seed, 14) * 0.02),
                angle.sin() * reach,
            ];
            out.push((
                Branch {
                    id: branch.id,
                    parent: Some(branch.id),
                    start,
                    end: add(start, delta),
                    radius: tree.height * 0.00065,
                    order: 2,
                },
                true,
            ));
        }
    }
    out
}

/// A leafy lateral shoot is an actual child of an existing structural twig.
/// These presentation subdivisions retain the structural branch's identity.
struct Shoot {
    root: V,
    tip: V,
    direction: V,
    seed: u64,
}
impl Shoot {
    fn new(
        tree: &Tree,
        branch: &super::branch_graph::Branch,
        seed: u64,
        i: usize,
        count: usize,
        evergreen: bool,
    ) -> Self {
        let seed = hash(seed ^ (i as u64 + 1) * 32452843);
        let tangent = unit(sub(branch.end, branch.start));
        let (side, up) = basis(tangent);
        let fraction = 0.12 + 0.84 * (i as f64 + 0.5) / count as f64;
        let root = add(branch.start, mul(sub(branch.end, branch.start), fraction));
        let angle = i as f64 * 2.399963229728653 + random(seed, 3) * 0.5;
        let radial = add(mul(side, angle.cos()), mul(up, angle.sin()));
        let direction = unit(add(
            add(mul(tangent, 0.36), mul(radial, 0.85)),
            [0., if evergreen { 0.24 } else { 0.02 }, 0.],
        ));
        let reach =
            tree.height * if evergreen { 0.067 } else { 0.064 } * (0.76 + random(seed, 5) * 0.52);
        Self {
            root,
            tip: add(root, mul(direction, reach)),
            direction,
            seed,
        }
    }
    fn leaf_attachment(&self, i: usize, count: usize, profile: Profile) -> (V, V, V, V) {
        let seed = hash(self.seed ^ (i as u64 + 1) * 982451653);
        let (side, _) = basis(self.direction);
        let sign = if i % 2 == 0 { -1. } else { 1. };
        let stem = add(
            self.root,
            mul(
                sub(self.tip, self.root),
                0.15 + 0.80 * (i as f64 + 0.5) / count as f64,
            ),
        );
        let axis = unit(add(
            add(mul(self.direction, 0.28), mul(side, sign * 0.88)),
            [0., 0.10 + random(seed, 3) * 0.30, 0.],
        ));
        let normal = unit(sub([0., 1., 0.], mul(axis, axis[1])));
        let base = add(
            stem,
            mul(axis, profile.leaf_length * (0.16 + random(seed, 4) * 0.10)),
        );
        (stem, base, axis, normal)
    }
}

fn tube(
    mesh: &mut Mesh,
    tree: &Tree,
    profile: Profile,
    start: V,
    end: V,
    radius: f64,
    end_radius: f64,
    sides: usize,
    steps: usize,
    id: u32,
    time: f64,
) {
    let delta = sub(end, start);
    let len = length(delta);
    let tangent = unit(delta);
    let (e, n) = basis(tangent);
    let first = mesh.vertices.len() as u32;
    for step in 0..=steps {
        let t = step as f64 / steps as f64;
        // All rings share normals along the taper, including the root flare.
        let r = radius + (end_radius - radius) * t;
        for side in 0..=sides {
            let u = side as f64 / sides as f64;
            let angle = u * std::f64::consts::TAU;
            let radial = add(mul(e, angle.cos()), mul(n, angle.sin()));
            let p = add(add(start, mul(delta, t)), mul(radial, r));
            let normal = unit(add(
                radial,
                mul(tangent, (radius - end_radius) / len.max(0.001)),
            ));
            mesh.vertices.push(vertex(
                tree.wind(p, time),
                normal,
                [u as f32, (t * len) as f32],
                profile.bark_color,
                0,
                profile,
                0.86,
                id,
            ));
        }
    }
    let stride = (sides + 1) as u32;
    for step in 0..steps as u32 {
        for side in 0..sides as u32 {
            let a = first + step * stride + side;
            let b = a + 1;
            let c = b + stride;
            let d = a + stride;
            mesh.indices.extend([a, b, c, a, c, d]);
        }
    }
}

fn petiole(
    mesh: &mut Mesh,
    tree: &Tree,
    profile: Profile,
    stem: V,
    base: V,
    normal: V,
    id: u32,
    time: f64,
) {
    let side = mul(unit(cross(sub(base, stem), normal)), 0.0009);
    let make = |p| {
        vertex(
            tree.wind(p, time),
            normal,
            [0., 0.],
            profile.bark_color,
            0,
            profile,
            0.8,
            id,
        )
    };
    let a = make(add(stem, side));
    let b = make(sub(stem, side));
    let c = make(sub(base, side));
    let d = make(add(base, side));
    mesh.tri(a, b, c);
    mesh.tri(a, c, d);
}

fn leaf_mesh(
    mesh: &mut Mesh,
    tree: &Tree,
    profile: Profile,
    base: V,
    axis: V,
    normal: V,
    length: f64,
    width: f64,
    color: [f32; 3],
    occlusion: f32,
    id: u32,
    time: f64,
) {
    let across = unit(cross(normal, axis));
    let make = |u: f64, v: f64| {
        let bend = profile.leaf_curl * length * (2. * (u - 0.5).powi(2) - 0.5 + v * v * 0.35);
        let p = add(
            base,
            add(
                add(mul(axis, u * length), mul(across, v * width)),
                mul(normal, bend),
            ),
        );
        vertex(
            tree.wind(p, time),
            leaf_normal(normal, axis, across, length, width, profile.leaf_curl, u, v),
            [u as f32, (v + 0.5) as f32],
            color,
            1,
            profile,
            occlusion,
            id,
        )
    };
    let fallback = [
        [0., 0.],
        [0.28, -0.40],
        [0.67, -0.46],
        [1., 0.],
        [0.67, 0.46],
        [0.28, 0.40],
    ];
    let outline = super::species::asset(profile)
        .map(|a| a.outline.as_slice())
        .unwrap_or(&fallback);
    let stride = if outline.len() > 16 { 2 } else { 1 };
    let sampled: Vec<_> = outline.iter().step_by(stride).collect();
    let first = mesh.vertices.len() as u32;
    mesh.vertices.push(make(0.5, 0.));
    for p in &sampled {
        mesh.vertices.push(make(p[0], p[1]));
    }
    for i in 0..sampled.len() as u32 {
        mesh.indices.extend([
            first,
            first + 1 + i,
            first + 1 + (i + 1) % sampled.len() as u32,
        ]);
    }
}

fn spray(
    mesh: &mut Mesh,
    tree: &Tree,
    profile: Profile,
    centre: V,
    axis: V,
    across: V,
    normal: V,
    length: f64,
    width: f64,
    color: [f32; 3],
    material: u32,
    occlusion: f32,
    id: u32,
    time: f64,
    detail: Detail,
) {
    let make = |u: f64, v: f64| {
        let bend = 0.18 * length * (u * u + v * v);
        let p = add(
            centre,
            add(
                add(mul(axis, u * length), mul(across, v * width)),
                mul(normal, bend),
            ),
        );
        let n = unit(sub(
            normal,
            add(mul(axis, 0.36 * u), mul(across, 0.36 * v * length / width)),
        ));
        vertex(
            tree.wind(p, time),
            n,
            [(u + 0.5) as f32, (v + 0.5) as f32],
            color,
            material,
            profile,
            occlusion,
            id,
        )
    };
    let a = make(-0.5, -0.5);
    let b = make(0.5, -0.5);
    let c = make(0.5, 0.5);
    let d = make(-0.5, 0.5);
    let offset = mesh.vertices.len() as u32;
    mesh.vertices.extend([a, b, c, d]);
    if detail == Detail::Near {
        mesh.vertices.push(make(0., 0.));
        mesh.indices.extend([
            offset,
            offset + 1,
            offset + 4,
            offset + 1,
            offset + 2,
            offset + 4,
            offset + 2,
            offset + 3,
            offset + 4,
            offset + 3,
            offset,
            offset + 4,
        ]);
    } else {
        mesh.indices.extend([
            offset,
            offset + 1,
            offset + 2,
            offset,
            offset + 2,
            offset + 3,
        ]);
    }
}

/// Shared analytic silhouette for individual leaves and perforated leaf sprays.
/// The fragment shaders use the equivalent equations, including shadow passes.
pub fn coverage(uv: [f64; 2], spray: bool) -> f64 {
    let ellipse = |x: f64, y: f64, rx: f64, ry: f64| {
        1. - ((uv[0] - x) / rx).powi(2) - ((uv[1] - y) / ry).powi(2)
    };
    if !spray {
        return ellipse(0.5, 0.5, 0.50, 0.48);
    }
    proxy_coverage(uv, 0.5, 1.)
}

/// Matches plantSpray in the native material/shadow shaders. Each small twig
/// volume carries its own seed instead of repeating one visible leaf grid.
pub fn proxy_coverage(uv: [f64; 2], seed: f64, cover: f64) -> f64 {
    let uv = uv.map(|v| v as f32);
    let seed = seed as f32;
    let fract = |v: f32| v - v.floor();
    let cell = [(uv[0] * 7.).floor(), (uv[1] * 6.).floor()];
    let mut q = [fract(uv[0] * 7.) - 0.5, fract(uv[1] * 6.) - 0.5];
    let mut h = fract((cell[0] + seed * 19.17) * 0.1031 + (cell[1] + seed * 47.33) * 0.11369);
    h = fract(h * (h + 33.33) * (h + h));
    let h2 = fract(h * 13.73 + seed * 0.37);
    if h2 > cover as f32 {
        return -1.;
    }
    q[0] -= (h - 0.5) * 0.60;
    q[1] -= (h2 - 0.5) * 0.60;
    let mut d = [h * 2. - 1., 0.35 + h2];
    let norm = (d[0] * d[0] + d[1] * d[1]).sqrt();
    d = d.map(|v| v / norm);
    let r = [
        (q[0] * d[0] + q[1] * d[1]) / (0.46 * (0.8 + 0.2 * h)),
        (-q[0] * d[1] + q[1] * d[0]) / (0.36 * (0.8 + 0.2 * h2)),
    ];
    let edge =
        1. - ((uv[0] - 0.5) / 0.50).powi(2) - ((uv[1] - 0.5) / 0.48).powi(2) + (h - 0.5) * 0.35;
    (1. - r[0] * r[0] - r[1] * r[1]).min(edge) as f64
}

/// Lighting fallback for the existing RGB path: diffuse, two-sided transmission
/// and procedural bark relief. Native material path additionally uses sun shadows.
pub fn shade(v: &Vertex, sun: V, view: V, visibility: f64) -> [f32; 3] {
    let mut n = unit(v.normal);
    let sun = unit(sun);
    let view = unit(view);
    let mut base = v.color.map(f64::from);
    if v.material == 0 {
        let ridge = (v.uv[0] as f64 * 180. + (v.uv[1] as f64 * 5.).sin() * 0.7).sin();
        let (e, _) = basis(n);
        n = unit(add(n, mul(e, ridge * 0.28)));
        base = base.map(|c| c * (0.86 + 0.14 * ridge));
    }
    if dot(n, view) < 0. && v.material != 0 {
        n = mul(n, -1.);
    }
    let lambert = dot(n, sun).max(0.);
    let back = dot(mul(n, -1.), sun).max(0.);
    let wrap = ((dot(n, sun) + 0.35) / 1.35).max(0.);
    let transmission = if v.material == 0 {
        0.
    } else {
        (if v.material == 2 {
            0.42
        } else {
            v.transmission
        }) as f64
            * back
            * (0.45 + 0.55 * dot(mul(view, -1.), sun).max(0.).powi(3))
    };
    let light = 0.19 * v.occlusion as f64
        + visibility.clamp(0., 1.) * (0.66 * lambert + 0.15 * wrap + transmission);
    std::array::from_fn(|i| (base[i] * light) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vegetation::{Site, initial_state, profiles::PROFILES};
    fn tree() -> Tree {
        let site = Site {
            id: 42,
            normal: [0., 1., 0.],
            origin: [0., crate::terrain::RADIUS, 0.],
            profile: 0,
            moisture: 0.6,
            soil_depth: 1.,
        };
        Tree::generate(site, &initial_state(site), PROFILES[0])
    }
    #[test]
    fn leaf_shoots_and_petioles_share_exact_structural_attachment() {
        let t = tree();
        let profile = PROFILES[0];
        for branch in t.branches.iter().filter(|b| b.order == 2) {
            let seed = hash(t.site.id ^ branch.id as u64 * 7919);
            for i in 0..10 {
                let shoot = Shoot::new(&t, branch, seed, i, 10, false);
                let offset = sub(shoot.root, branch.start);
                assert!(length(cross(offset, sub(branch.end, branch.start))) < 1e-9);
                for leaf in 0..12 {
                    let (stem, base, axis, normal) = shoot.leaf_attachment(leaf, 12, profile);
                    assert!(length(cross(sub(stem, shoot.root), shoot.direction)) < 1e-9);
                    let mut mesh = Mesh::default();
                    leaf_mesh(
                        &mut mesh,
                        &t,
                        profile,
                        base,
                        axis,
                        normal,
                        profile.leaf_length,
                        profile.leaf_width,
                        profile.leaf_color,
                        0.7,
                        branch.id,
                        1.2,
                    );
                    let attachment = mesh
                        .vertices
                        .iter()
                        .find(|v| v.uv == [0., 0.5])
                        .expect("leaf has a base");
                    assert!(length(sub(attachment.position, t.wind(base, 1.2))) < 1e-10);
                    assert!(mesh.vertices.iter().all(|v| v.branch_id == branch.id));
                }
            }
        }
    }
    #[test]
    fn hardwood_subdivision_is_a_connected_hierarchy_with_original_damage_ids() {
        let t = tree();
        let twigs = broadleaf_twigs(&t, PROFILES[0]);
        assert!(twigs.len() > 500);
        for twig in &twigs {
            let branch = t
                .branches
                .iter()
                .find(|b| b.id == twig.id)
                .expect("subdivision retains a living branch ID");
            if twig.depth == 0 {
                let axis = sub(branch.end, branch.start);
                assert!(length(cross(sub(twig.start, branch.start), axis)) < 1e-8);
            } else {
                assert!(twigs.iter().any(|parent| parent.depth + 1 == twig.depth
                    && parent.id == twig.id
                    && parent.end == twig.start));
            }
            assert!(twig.radius > 0. && length(sub(twig.end, twig.start)) > 0.001);
        }
    }
    #[test]
    fn hardwood_leaf_bases_do_not_move_at_the_middle_lod() {
        let t = tree();
        let near = build(&t, PROFILES[0], Detail::Near, 0.);
        let middle = build(&t, PROFILES[0], Detail::Middle, 0.);
        let bases = |m: &Mesh| {
            m.vertices
                .iter()
                .filter(|v| v.material == 1 && v.uv == [0., 0.5])
                .map(|v| v.position.map(f64::to_bits))
                .collect::<std::collections::BTreeSet<_>>()
        };
        assert!(bases(&near).len() >= 1900);
        assert_eq!(bases(&near), bases(&middle));
        assert!(near.vertices.iter().any(|v| v.material == 2));
        assert!(
            near.vertices
                .iter()
                .filter(|v| v.material == 2)
                .all(|v| v.roughness >= 0.25 && v.roughness <= 0.85)
        );
    }
    #[test]
    fn cutting_a_limb_does_not_reassign_its_crown_to_a_surviving_branch() {
        let original = tree();
        let profile = PROFILES[0];
        let full = broadleaf_twigs(&original, profile);
        let mut state = initial_state(original.site);
        state.broken_branches.insert(4);
        let cut = Tree::generate(original.site, &state, profile);
        let expected: Vec<_> = full
            .iter()
            .filter(|t| cut.branches.iter().any(|b| b.id == t.id))
            .map(|t| (t.id, t.start, t.control, t.end, t.leafy))
            .collect();
        let actual: Vec<_> = broadleaf_twigs(&cut, profile)
            .iter()
            .map(|t| (t.id, t.start, t.control, t.end, t.leafy))
            .collect();
        assert!(actual.len() < full.len());
        assert_eq!(actual, expected);
    }
    #[test]
    fn compact_proxy_masks_are_individual_and_shed_leaves_inside_each_twig_volume() {
        let mut full = 0;
        let mut partial = 0;
        let mut different = 0;
        for y in 0..96 {
            for x in 0..112 {
                let uv = [(x as f64 + 0.5) / 112., (y as f64 + 0.5) / 96.];
                let a = proxy_coverage(uv, 0.37, 1.) >= 0.;
                let b = proxy_coverage(uv, 0.73, 1.) >= 0.;
                let thin = proxy_coverage(uv, 0.37, 0.45) >= 0.;
                full += usize::from(a);
                partial += usize::from(thin);
                different += usize::from(a != b);
                assert!(!thin || a);
            }
        }
        assert!(partial > full / 5 && partial < full * 4 / 5);
        assert!(different > 1000);
    }
    #[test]
    fn indexed_canopies_are_bounded_without_expanding_every_triangle_vertex() {
        for profile in 2..PROFILES.len() {
            let site = Site {
                id: 77,
                normal: [0., 1., 0.],
                origin: [0.; 3],
                profile,
                moisture: 0.5,
                soil_depth: 0.6,
            };
            let t = Tree::generate(site, &initial_state(site), PROFILES[profile]);
            let mesh = build(&t, PROFILES[profile], Detail::Near, 0.);
            assert!(
                mesh.triangles() < 60000,
                "{}: {} triangles",
                PROFILES[profile].name,
                mesh.triangles()
            );
            assert!(
                mesh.vertices.len() < mesh.indices.len(),
                "indexed leaf and wood surfaces must share vertices"
            );
            assert!(
                mesh.indices
                    .iter()
                    .all(|&i| (i as usize) < mesh.vertices.len())
            );
            assert!(mesh.vertices.iter().all(|v| {
                v.position
                    .iter()
                    .chain(v.normal.iter())
                    .all(|x| x.is_finite())
            }));
        }
    }
    #[test]
    fn winter_and_partial_leaf_drop_preserve_the_same_branch_mesh() {
        let tree = tree();
        let profile = PROFILES[0];
        for detail in [Detail::Near, Detail::Middle, Detail::Far] {
            let summer = build_seasonal(&tree, profile, detail, 0., 1.);
            let autumn = build_seasonal(&tree, profile, detail, 0., 0.5);
            let winter = build_seasonal(&tree, profile, detail, 0., 0.);
            assert!(summer.vertices.iter().any(|v| v.material > 0));
            assert!(winter.vertices.iter().all(|v| v.material == 0));
            let wood = |mesh: &Mesh| {
                mesh.vertices
                    .iter()
                    .filter(|v| v.material == 0)
                    .map(|v| (v.position, v.branch_id))
                    .collect::<Vec<_>>()
            };
            assert_eq!(wood(&summer), wood(&winter));
            assert_eq!(wood(&summer), wood(&autumn));
            assert!(
                autumn.vertices.len() >= winter.vertices.len()
                    && autumn.vertices.len() <= summer.vertices.len()
            );
            assert!(autumn.vertices.iter().filter(|v| v.material > 0).all(|v| {
                summer
                    .vertices
                    .iter()
                    .any(|s| s.material == v.material && s.position == v.position)
            }));
        }
    }
    #[test]
    fn curved_leaves_and_open_sprays() {
        let t = tree();
        let mesh = build(&t, PROFILES[0], Detail::Near, 0.);
        assert!(
            mesh.vertices
                .iter()
                .any(|v| v.material == 1 && v.transmission > 0.)
        );
        assert!(mesh.vertices.iter().all(|v| {
            v.position
                .iter()
                .chain(v.normal.iter())
                .all(|x| x.is_finite())
        }));
        assert!(coverage([0.0, 0.0], true) < 0.);
        assert!(coverage([0.525, 0.53125], true) > 0.);
    }
    #[test]
    fn leafy_crowns_keep_vertical_coverage_at_each_detail() {
        let t = tree();
        for detail in [Detail::Near, Detail::Middle, Detail::Far] {
            let mesh = build(&t, PROFILES[0], detail, 0.);
            // Ground-level views must see crown area from both horizontal axes.
            // A large horizontal fan has almost no area in these projections.
            for axis in [0, 2] {
                let area: f64 = mesh
                    .indices
                    .chunks_exact(3)
                    .map(|i| {
                        [
                            mesh.vertices[i[0] as usize],
                            mesh.vertices[i[1] as usize],
                            mesh.vertices[i[2] as usize],
                        ]
                    })
                    .filter(|v| v[0].material > 0)
                    .map(|v| {
                        let a = sub(v[1].position, v[0].position);
                        let b = sub(v[2].position, v[0].position);
                        (a[axis] * b[1] - a[1] * b[axis]).abs() * 0.5
                    })
                    .sum();
                assert!(
                    area > t.crown_radius * t.crown_radius * 2.,
                    "{detail:?}: {area}"
                );
            }
        }
    }
    #[test]
    fn wind_keeps_roots_fixed() {
        let t = tree();
        assert_eq!(t.wind([0.; 3], 2.), [0.; 3]);
        assert_ne!(
            t.wind([0., t.height, 0.], 0.),
            t.wind([0., t.height, 0.], 1.)
        );
    }

    #[test]
    fn wind_normals_follow_the_deformed_surface_above_and_below_bending_limits() {
        let t = tree();
        let normal = unit([0.3, 1., -0.4]);
        let (a, b) = basis(normal);
        let epsilon = 1e-5;
        for height in [-1., t.height * 0.4, t.height + 1.] {
            let p = [0.2, height, -0.1];
            let derivative = |axis: V| {
                unit(sub(
                    t.wind(add(p, mul(axis, epsilon)), 1.7),
                    t.wind(sub(p, mul(axis, epsilon)), 1.7),
                ))
            };
            let n = t.wind_normal(p, normal, 1.7);
            assert!(dot(n, derivative(a)).abs() < 1e-8);
            assert!(dot(n, derivative(b)).abs() < 1e-8);
        }
    }
    #[test]
    fn detail_reduces_geometry() {
        let t = tree();
        assert!(
            build(&t, PROFILES[0], Detail::Near, 0.).triangles()
                > build(&t, PROFILES[0], Detail::Middle, 0.).triangles()
        );
        assert!(
            build(&t, PROFILES[0], Detail::Middle, 0.).triangles()
                > build(&t, PROFILES[0], Detail::Far, 0.).triangles()
        );
    }

    #[test]
    fn narrow_curved_leaf_normals_match_surface_tangents() {
        let normal = unit([0.2, 1., -0.3]);
        let (axis, across) = basis(normal);
        for width in [0.025, 0.085, 0.3] {
            let length = 0.15;
            let curl = 0.21;
            let surface = |u: f64, v: f64| {
                add(
                    add(mul(axis, (u - 0.5) * length), mul(across, v * width)),
                    mul(
                        normal,
                        curl * length * (2. * (u - 0.5).powi(2) + 0.35 * v * v),
                    ),
                )
            };
            for (u, v) in [(0.28, -0.40), (0.67, 0.46), (0.5, 0.)] {
                let epsilon = 1e-5;
                let du = unit(sub(surface(u + epsilon, v), surface(u - epsilon, v)));
                let dv = unit(sub(surface(u, v + epsilon), surface(u, v - epsilon)));
                let n = leaf_normal(normal, axis, across, length, width, curl, u, v);
                assert!(dot(n, du).abs() < 1e-9);
                assert!(dot(n, dv).abs() < 1e-9);
                assert!((crate::vegetation::math::length(n) - 1.).abs() < 1e-12);
            }
        }
    }
}

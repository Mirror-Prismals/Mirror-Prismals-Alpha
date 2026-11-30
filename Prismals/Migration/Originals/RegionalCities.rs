//! Bounded procedural cities using the existing venue renderer and solid contact.
use super::*;
use crate::terrain::regions;
use std::sync::{Arc, OnceLock};
pub(crate) const GLASS_TAG: f32 = 70.;
pub(crate) const CITY_TAG: f32 = 71.;
pub(crate) struct City {
    pub center: V,
    pub origin: V,
    pub venue: Arc<Venue>,
}
pub(crate) fn cities() -> &'static [City; 4] {
    static CITIES: OnceLock<[City; 4]> = OnceLock::new();
    CITIES.get_or_init(|| {
        [
            build(regions::EAST_CITY, 0., true, false),
            build(regions::WEST_CITY, 0., false, false),
            build(0., regions::ICE_CITY_NORTH, true, true),
            jungle_city(),
        ]
    })
}
pub(crate) fn nearby(eye: V, range: f64) -> Option<&'static City> {
    if !crate::modding::provides("regional_cities"){return None;}
    if crate::terrain::nightworld::active(eye) {
        return None;
    }
    cities()
        .iter()
        .find(|city| length(sub(eye, city.center)) < range)
}
fn ground(x: f64, z: f64) -> f64 {
    let n = unit([x, crate::terrain::RADIUS, z]);
    n[1] * (crate::terrain::RADIUS + crate::terrain::height(n)) - crate::terrain::RADIUS
}
fn panel(v: &mut Venue, c: V, side: usize, width: f64, height: f64, surface: Surface) {
    let (dx, dz) = if side < 2 {
        (width * 0.5, 0.)
    } else {
        (0., width * 0.5)
    };
    let h = height * 0.5;
    let p = [
        [c[0] - dx, c[1] - h, c[2] - dz],
        [c[0] + dx, c[1] - h, c[2] + dz],
        [c[0] + dx, c[1] + h, c[2] + dz],
        [c[0] - dx, c[1] + h, c[2] - dz],
    ];
    v.triangle([p[0], p[1], p[2]], surface, false);
    v.triangle([p[0], p[2], p[3]], surface, false);
}
fn build(east: f64, north: f64, stained: bool, ice: bool) -> City {
    let x = east + regions::TOWN_X;
    let z = regions::TOWN_Z - north;
    let offset = [x, ground(x, z), z];
    let origin = add([0., crate::terrain::RADIUS, 0.], offset);
    let mut v = Venue {
        monastery: None,
        laboratory: None,
        #[cfg(test)]
        plan_roads: Vec::new(),
        vertices: Vec::new(),
        speakers: Vec::new(),
        computer_position: [0.; 3],
        eq_profiles: Value::Null,
        park: None,
        implicit_floor: false,
        solids: Vec::new(),
        ramps: Vec::new(),
        acoustic_triangles: Vec::new(),
        acoustic: Snapshot::parse(
            &json!({"revision":1,"origin":[0,0,0],"triangles":[],"solids":[]}),
        )
        .expect("empty city geometry"),
        revision: 1,
    };
    let stone = if ice {
        [0.67, 0.88, 0.96]
    } else if stained {
        [0.86, 0.73, 0.48]
    } else {
        [0.84, 0.91, 0.91]
    };
    // Human-scale grid with an open cross-axis promenade and civic square.
    for row in -4i32..=4 {
        for col in -4i32..=4 {
            if row == 0 || col == 0 {
                continue;
            }
            let bx = x + col as f64 * 105.;
            let bz = z + row as f64 * 105.;
            let seed = ((row + 5) * 17 + (col + 5) * 31) as usize;
            let base = ground(bx, bz) + 0.12;
            let h = if stained {
                38. + (seed % 6) as f64 * 13.
            } else {
                60. + (seed % 7) as f64 * 22.
            };
            let width = if stained { 48. } else { 42. };
            v.box_mesh(
                [bx, base + 1., bz],
                [width + 9., 2., width + 9.],
                stone,
                0.,
                true,
            );
            for tier in 0..3 {
                let w = width - tier as f64 * 8.;
                let bottom = base + 2. + h * tier as f64 / 3.;
                let top = bottom + h / 3.;
                let shell_start = v.vertices.len();
                v.box_mesh(
                    [bx, (bottom + top) * 0.5, bz],
                    [w, h / 3., w],
                    stone,
                    0.,
                    true,
                );
                // Solid contact keeps the full shell. Visual wall faces are
                // tiled below so glass never overlaps an opaque backing face.
                let caps = v.vertices[shell_start + 12..shell_start + 24].to_vec();
                v.vertices.truncate(shell_start);
                v.vertices.extend(caps);
                v.box_mesh([bx, top, bz], [w + 2., 0.7, w + 2.], stone, 0., false);
                for side in 0..4 {
                    let wall = |u: f64, y: f64| match side {
                        0 => [bx + u, y, bz - w * 0.5 - 0.04],
                        1 => [bx + u, y, bz + w * 0.5 + 0.04],
                        2 => [bx - w * 0.5 - 0.04, y, bz + u],
                        _ => [bx + w * 0.5 + 0.04, y, bz + u],
                    };
                    for i in 0..=5 {
                        panel(
                            &mut v,
                            wall((i as f64 - 2.5) * w / 5., (bottom + top) * 0.5),
                            side,
                            0.6,
                            h / 3.,
                            stone.into(),
                        );
                    }
                    for i in 0..=3 {
                        panel(
                            &mut v,
                            wall(0., bottom + i as f64 * h / 9.),
                            side,
                            w,
                            1.2,
                            stone.into(),
                        );
                    }
                    for bay in 0..5 {
                        for floor in 0..3 {
                            let u = (bay as f64 - 2.) * w / 5.;
                            let y = bottom + (floor as f64 + 0.5) * h / 9.;
                            let color = if ice {
                                [0.45, 0.85 + 0.02 * (bay % 3) as f32, 0.98]
                            } else if stained {
                                [
                                    [0.95, 0.12, 0.25],
                                    [0.12, 0.65, 0.95],
                                    [0.98, 0.64, 0.1],
                                    [0.38, 0.92, 0.68],
                                    [0.65, 0.25, 0.94],
                                ][(seed + bay + floor + side) % 5]
                            } else {
                                [0.22, 0.72 + 0.03 * (bay % 3) as f32, 0.82]
                            };
                            let glass = Surface {
                                color,
                                tag: GLASS_TAG,
                            };
                            let (cx, cz, sx, sz) = match side {
                                0 => (bx + u, bz - w * 0.5 - 0.04, w / 5. - 0.6, 0.08),
                                1 => (bx + u, bz + w * 0.5 + 0.04, w / 5. - 0.6, 0.08),
                                2 => (bx - w * 0.5 - 0.04, bz + u, 0.08, w / 5. - 0.6),
                                _ => (bx + w * 0.5 + 0.04, bz + u, 0.08, w / 5. - 0.6),
                            };
                            // Colored panels divided by the exposed stone/lead mullions.
                            let half = (h / 9. - 1.2) * 0.5;
                            let (dx, dz) = if side < 2 {
                                (sx * 0.5, 0.)
                            } else {
                                (0., sz * 0.5)
                            };
                            let corners = [
                                [cx - dx, y - half, cz - dz],
                                [cx + dx, y - half, cz + dz],
                                [cx + dx, y + half, cz + dz],
                                [cx - dx, y + half, cz - dz],
                            ];
                            if stained {
                                let center = [cx, y, cz];
                                let points = [
                                    add(center, [-dx, 0., -dz]),
                                    add(center, [0., -half, 0.]),
                                    add(center, [dx, 0., dz]),
                                    add(center, [0., half, 0.]),
                                ];
                                for i in 0..4 {
                                    v.triangle(
                                        [corners[i], points[i], points[(i + 1) % 4]],
                                        glass,
                                        false,
                                    );
                                }
                                let jewel = Surface {
                                    color: [color[1], color[2], color[0]],
                                    tag: GLASS_TAG,
                                };
                                v.triangle([points[0], points[1], points[2]], jewel, false);
                                v.triangle([points[0], points[2], points[3]], jewel, false);
                            } else {
                                v.triangle([corners[0], corners[1], corners[2]], glass, false);
                                v.triangle([corners[0], corners[2], corners[3]], glass, false);
                            }
                        }
                    }
                }
            }
            if !stained {
                // Roof gardens and slim sky bridges give the western city a civic,
                // terraced silhouette rather than a wall of identical towers.
                v.box_mesh(
                    [bx, base + h + 2.6, bz],
                    [22., 0.5, 22.],
                    [0.28, 0.48, 0.23],
                    0.,
                    false,
                );
                if col < 4 && col != -1 {
                    v.box_mesh([bx + 52.5, base + 25., bz], [65., 1.4, 8.], stone, 0., true);
                }
            } else {
                let apex = [bx, base + h + 20., bz];
                let y = base + h + 2.;
                let corners = [
                    [bx - 16., y, bz - 16.],
                    [bx + 16., y, bz - 16.],
                    [bx + 16., y, bz + 16.],
                    [bx - 16., y, bz + 16.],
                ];
                for i in 0..4 {
                    v.triangle(
                        [corners[i], corners[(i + 1) % 4], apex],
                        Surface {
                            color: if ice { [0.68, 0.94, 1.] } else { [0.96, 0.70, 0.24] },
                            tag: GLASS_TAG,
                        },
                        false,
                    );
                }
            }
        }
    }
    // The open cross-axis streets retain shared terrain for walking; no
    // nearly coplanar paving layer fights the ground at distant viewpoints.
    assert!(v.vertices.len() / 3 < MAX_TRIANGLES);
    // Keep shader coordinates near each city, just as the original theatre
    // keeps its local material camera near town. World X is up to 25 km here.
    for vertex in &mut v.vertices {
        for i in 0..3 {
            vertex[i] -= offset[i] as f32;
        }
        if vertex[6] == 0. {
            vertex[6] = CITY_TAG;
        }
    }
    for solid in &mut v.solids {
        solid.center = sub(solid.center, offset);
    }
    for triangle in &mut v.acoustic_triangles {
        for p in triangle {
            *p = sub(*p, offset);
        }
    }
    v.acoustic = Snapshot::parse(&v.geometry_snapshot([0.; 3])).expect("city geometry");
    City {
        center: origin,
        origin,
        venue: Arc::new(v),
    }
}
// Build directly in a local double-precision frame. No large world coordinate
// is packed into f32 before subtracting the origin.
fn jungle_city() -> City {
    let n=regions::southern_normal(0.,regions::JUNGLE_CITY_SOUTH);
    let origin=mul(n,crate::terrain::RADIUS+crate::terrain::height(n));
    let mut v=Venue {
        monastery:None,laboratory:None,
        #[cfg(test)] plan_roads:Vec::new(),
        vertices:Vec::new(),speakers:Vec::new(),computer_position:[0.;3],eq_profiles:Value::Null,
        park:None,implicit_floor:false,solids:Vec::new(),ramps:Vec::new(),acoustic_triangles:Vec::new(),
        acoustic:Snapshot::parse(&json!({"revision":1,"origin":[0,0,0],"triangles":[],"solids":[]})).unwrap(),revision:1,
    };
    let ground=|x:f64,z:f64| {
        let wx=origin[0]+x;let wz=origin[2]+z;
        let wy=(crate::terrain::RADIUS.powi(2)-wx*wx-wz*wz).sqrt();
        let n=unit([wx,wy,wz]);
        n[1]*(crate::terrain::RADIUS+crate::terrain::height(n))-origin[1]
    };
    let stone=Surface{color:[0.74,0.87,0.84],tag:CITY_TAG};
    let glass=Surface{color:[0.18,0.84,0.81],tag:GLASS_TAG};
    let lava=Surface{color:[1.,0.20,0.015],tag:72.};
    for row in -4i32..=4 {for col in -4i32..=4 {
        if row==0 || col==0 {continue;}
        let x=col as f64*90.;let z=row as f64*90.;let y=ground(x,z);
        let h=45.+((row+5)*13+(col+5)*7).rem_euclid(8) as f64*15.;
        v.box_mesh([x,y+1.,z],[65.,2.,65.],stone,0.,true);
        v.box_mesh([x,y+h/2.+2.,z],[36.,h,36.],glass,0.,true);
        for level in 0..=(h/12.) as usize {
            v.box_mesh([x,y+2.+level as f64*12.,z],[40.,0.65,40.],stone,0.,false);
        }
        v.box_mesh([x,y+h+3.,z],[32.,1.,32.],[0.08,0.34,0.16],0.,false);
    }}
    // Raised lava channels keep the geological terrain intact. Clear panes have
    // solid contact, perimeter seals and sparse reflective streaks; the center
    // stays optically clear, so molten rock below is visible from both sides.
    for axis in 0..2 {for tile in -45..=45 {
        let a=tile as f64*10.;let (x,z)=if axis==0{(a,0.)}else{(0.,a)};
        let y=ground(x,z);
        let dims=if axis==0{[10.,0.5,14.]}else{[14.,0.5,10.]};
        v.box_mesh([x,y+0.4,z],dims,stone,0.,true);
        v.box_mesh([x,y+0.75,z],if axis==0{[9.8,0.08,11.]}else{[11.,0.08,9.8]},lava,0.,false);
        v.solids.push(Solid{center:[x,y+2.1,z],size:if axis==0{[10.,0.2,12.]}else{[12.,0.2,10.]},yaw:0.});
        for side in [-1.,1.] {
            let center=if axis==0{[x,y+2.1,z+side*6.]}else{[x+side*6.,y+2.1,z]};
            v.box_mesh(center,if axis==0{[10.,0.22,0.14]}else{[0.14,0.22,10.]},glass,0.,false);
            let rail=if axis==0{[x,y+3.15,z+side*6.2]}else{[x+side*6.2,y+3.15,z]};
            v.box_mesh(rail,if axis==0{[10.,0.10,0.10]}else{[0.10,0.10,10.]},glass,0.,true);
        }
        v.box_mesh([x,y+2.12,z],if axis==0{[0.12,0.08,12.]}else{[12.,0.08,0.12]},glass,0.,false);
        v.box_mesh([x+1.,y+2.22,z],if axis==0{[0.05,0.01,7.]}else{[7.,0.01,0.05]},[0.64,0.91,0.95],25.,false);
    }}
    v.ramp(Ramp{x:[-6.,6.],z:[-467.,-455.],y:[ground(0.,-467.)+0.02,ground(0.,-450.)+2.2]},stone);
    v.ramp(Ramp{x:[-6.,6.],z:[455.,467.],y:[ground(0.,450.)+2.2,ground(0.,467.)+0.02]},stone);
    assert!(v.vertices.len()/3<MAX_TRIANGLES);
    v.acoustic=Snapshot::parse(&v.geometry_snapshot([0.;3])).unwrap();
    City{center:origin,origin,venue:Arc::new(v)}
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn southern_city_local_geometry_lava_and_walkable_glass() {
        let c=cities().last().unwrap();
        let (x,s)=regions::southern_coordinates(unit(c.origin));
        assert!(x.abs()<0.001 && (s-regions::JUNGLE_CITY_SOUTH).abs()<0.001);
        assert!(c.venue.vertices.iter().any(|v|v[6]==72.));
        assert!(c.venue.vertices.iter().all(|v|v[..3].iter().all(|n|n.abs()<1000.)));
        let floor=c.venue.solids.iter().find(|s|s.size==[10.,0.2,12.]).unwrap();
        assert!(floor.center[1].is_finite());
        assert!(c.venue.vertices.len()/3<MAX_TRIANGLES);
    }
    #[test]
    fn northern_ice_city_is_on_polar_ground() {
        let x=regions::TOWN_X/crate::terrain::RADIUS;
        let z=(regions::TOWN_Z-regions::ICE_CITY_NORTH)/crate::terrain::RADIUS;
        let n=[x,(1.-x*x-z*z).sqrt(),z];
        let eye=n.map(|v|v*(crate::terrain::RADIUS+28.));
        let city=nearby(eye,1_000.).expect("ice city at authored polar location");
        let (x,z)=regions::coordinates(unit(city.center));
        assert!(x.abs()<1. && (z+regions::ICE_CITY_NORTH).abs()<2.);
        assert!(regions::polar(unit(city.center)));
        assert!(city.venue.vertices.iter().any(|v|v[3]>0.6 && v[4]>0.85 && v[5]>0.9));
    }
    #[test]
    fn regional_cities_have_glass_geometry_and_solid_contact() {
        for c in cities() {
            assert!(c.venue.vertices.len() / 3 < MAX_TRIANGLES);
            assert!(c.venue.vertices.iter().any(|v| v[6] == GLASS_TAG));
            let selected = crate::base_system::layer_two::theatre_system::mesh(
                &Default::default(),
                &json!({"position":c.center}),
            )
            .unwrap()
            .unwrap();
            assert!(Arc::ptr_eq(&selected.1, &c.venue));
            let eye = add(c.center, [-700., 240., -750.]);
            assert!(
                crate::scene_assets::table_eye(&json!({"table_eye":sub(eye,selected.0)})).is_ok()
            );
            assert!(
                selected.2.vertices.is_empty(),
                "regional cities must not duplicate the theatre chair"
            );
            assert_eq!(c.venue.solids.len() > 200, true);
            assert!(c.venue.vertices.iter().flatten().all(|v| v.is_finite()));
            let b = &c.venue.solids[1];
            let y = b.center[1];
            let a = [b.center[0] - b.size[0] * 0.5 - 1., y, b.center[2]];
            let target = add(a, [2., 0., 0.]);
            let actual = c.venue.resolve_body(a, target, 1.7).0;
            assert!(actual[0] < target[0] - 0.1, "city wall must block movement");
        }
    }
}

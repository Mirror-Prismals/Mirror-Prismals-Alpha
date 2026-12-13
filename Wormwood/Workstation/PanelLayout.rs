//! Cardinal Origami geometry and the matching, resizable Blender gem cut.
//!
//! Layout source: Salamander137/BaseSystem/PanelSystem.cpp, computePanelSpan,
//! horizontalOwnsCorner, fitSideToHorizontalPanels and the four compute*Rect
//! functions (lines 67–307). Default policy: Salamander137/Host.h, PanelContext.
//! Gem source: Salamander137/Procedures/Shaders/DawGem.frag.wgsl, plane/support;
//! Art/AudioWorkstation/GemPanels/make_gem_panels.py, planes/cut_polyhedron.
//!
//! Rectangles use logical viewport pixels, origin at upper left. Mesh geometry
//! uses metres, +X right, +Y up, +Z out of the table at Z=0. Resizing evaluates
//! the original cut's halfspaces again, including its crown, clipped corners
//! and split pavilion. It never stretches a previously cut mesh's vertices.
use super::{
    gem_mesh::{PanelMesh, Vertex},
    panel_motion::{Edge, Snapshot},
};

pub(crate) use super::panel_layout_core::{Viewport, AdaptiveSpan, Options, Rect};
#[cfg(test)]
use super::panel_layout_core::{SIDE_FRACTION, FACE_INSET};
// All presentation and pointer consumers enter the same reload boundary.
pub(crate) fn layout(view: Viewport, motion: &Snapshot, options: Options) -> Result<[Rect; 4], String> {
    let hidden=super::panel_pages::config().hidden;
    let mut adjusted=*motion;
    if motion.mobile_page.is_none(){for e in 0..4{if hidden[e]{adjusted.extensions[e]=0.;adjusted.open[e]=false;adjusted.fullscreen[e]=0.;}}}
    let mut result=super::ui_reload::layout(view, &adjusted, options, false)
        .unwrap_or_else(|| super::panel_layout_core::layout(view, &adjusted, options))?;
    if motion.mobile_page.is_none(){for e in 0..4{if hidden[e]{result[e].x=-16384.;}}}
    Ok(result)
}
pub(crate) fn preamp_rect(view: Viewport, motion: &Snapshot, options: Options) -> Result<Rect, String> {
    super::ui_reload::layout(view, motion, options, true)
        .map(|result| result.map(|rects| rects[0]))
        .unwrap_or_else(|| super::panel_layout_core::preamp_rect(view, motion, options))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GestureAction {
    Open,
    Close,
    ToggleExpanded,
}

/// Cardinal's iOS panel gesture selection (Platform/iOS/TouchControls.h):
/// begin within 20 logical points of a screen edge or visible inner rim;
/// the blank 3D showcase also accepts the whole visible panel face.
/// finish with at least 36 points of travel and a 1.5:1 dominant panel axis.
/// The selected logical panel follows swaps; its real rendered bounds supply
/// the rim. Two-finger swipes use the same region/travel test and additionally
/// toggle left/bottom expansion, the mobile equivalent of Alt+edge arrow.
/// That two-finger expansion is an adaptation; Cardinal used one-finger
/// open/close and reserved size changes for its desktop modifier shortcut.
pub(crate) fn gesture(
    viewport: Viewport,
    snapshot: &Snapshot,
    options: Options,
    start: [f64; 2],
    delta: [f64; 2],
    touches: u32,
) -> Option<(Edge, GestureAction)> {
    let style = super::user_style::selected().ok()?;
    gesture_with_style(viewport, snapshot, options, start, delta, touches, style.as_deref())
}

// Explicit style injection keeps package-preview checks independent of global
// selection, including tests that run concurrently with ordinary gem tests.
pub(super) fn gesture_with_style(
    viewport: Viewport,
    snapshot: &Snapshot,
    options: Options,
    start: [f64; 2],
    delta: [f64; 2],
    touches: u32,
    style: Option<&super::user_style::Kit>,
) -> Option<(Edge, GestureAction)> {
    if !(1..=2).contains(&touches)
        || start.iter().chain(&delta).any(|value| !value.is_finite())
        || !(0.0..=viewport.width).contains(&start[0])
        || !(0.0..=viewport.height).contains(&start[1])
    {
        return None;
    }
    let rects = layout(viewport, snapshot, options).ok()?;
    let mut best_distance = 20.0;
    let mut selected = None;
    // Match the source's left/right/top/bottom ordering, including corner ties.
    for physical in [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom] {
        let logical = match physical {
            Edge::Left if options.swap_sides => Edge::Right,
            Edge::Right if options.swap_sides => Edge::Left,
            Edge::Top if options.swap_horizontal => Edge::Bottom,
            Edge::Bottom if options.swap_horizontal => Edge::Top,
            _ => physical,
        };
        let index = logical as usize;
        let custom = style.and_then(|kit|kit.surface(index,viewport,snapshot,options).ok().flatten());
        let rect = custom.map_or(rects[index],|surface|surface.visual_rect);
        let horizontal = matches!(physical, Edge::Left | Edge::Right);
        let coordinate = if horizontal { start[0] } else { start[1] };
        let edge_coordinate = match physical {
            Edge::Left | Edge::Top => 0.0,
            Edge::Right => viewport.width,
            Edge::Bottom => viewport.height,
        };
        let within = if horizontal {
            (rect.y..=rect.y + rect.height).contains(&start[1])
        } else {
            (rect.x..=rect.x + rect.width).contains(&start[0])
        };
        let rim = match physical {
            Edge::Left => rect.x + rect.width,
            Edge::Right => rect.x,
            Edge::Top => rect.y + rect.height,
            Edge::Bottom => rect.y,
        };
        let mut distance = (coordinate - edge_coordinate).abs();
        // Cardinal publishes regions while their animated extension exceeds .1,
        // even after the open target has changed during a closing animation.
        // A snap model can already be fully visible while the raw Origami
        // extension is still near zero. Its actual mesh determines coverage.
        if (custom.is_some() || snapshot.extensions[index] > 0.1) && within {
            // A concave custom mesh has no face in the empty parts of its AABB.
            if custom.is_none() { distance = distance.min((coordinate - rim).abs()); }
            // Blank 3D panels have no embedded controls competing for swipes.
            // Prefer the visible face over a nearby screen-edge activation zone.
            if (rect.x..=rect.x + rect.width).contains(&start[0])
                && (rect.y..=rect.y + rect.height).contains(&start[1])
                && custom.is_none_or(|_| style.is_some_and(|kit|
                    kit.hit_panel_point(index,viewport,snapshot,options,start).unwrap_or(false)))
            {
                distance = -1.0;
            }
        }
        if distance < best_distance {
            best_distance = distance;
            selected = Some((physical, logical));
        }
    }
    let (physical, logical) = selected?;
    let (along, across) = if matches!(physical, Edge::Left | Edge::Right) {
        (delta[0], delta[1])
    } else {
        (delta[1], delta[0])
    };
    if along.abs() < 36.0 || along.abs() <= across.abs() * 1.5 {
        return None;
    }
    if touches == 2 {
        return matches!(logical, Edge::Left | Edge::Bottom)
            .then_some((logical, GestureAction::ToggleExpanded));
    }
    let inward = match physical {
        Edge::Top | Edge::Left => along > 0.0,
        Edge::Bottom | Edge::Right => along < 0.0,
    };
    Some((
        logical,
        if inward {
            GestureAction::Open
        } else {
            GestureAction::Close
        },
    ))
}

type V = [f64; 3];
fn dot(a: V, b: V) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}
fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn unit(v: V) -> V {
    let length = dot(v, v).sqrt();
    v.map(|component| component / length)
}
fn normal(plane: [f64; 4]) -> V {
    [plane[0], plane[1], plane[2]]
}

/// Complete panel outlines for the central canvas and surrounding appearances.
/// Raw Origami slots remain the input to model fitting, never this resolved view.
pub(crate) fn visual_bounds(view: Viewport, motion: &Snapshot, options: Options)
    -> Result<[Rect; 4], String>
{
    let style = super::user_style::selected()?;
    visual_bounds_with_style(view, motion, options, style.as_deref())
}

pub(super) fn visual_bounds_with_style(view: Viewport, motion: &Snapshot, options: Options,
    style: Option<&super::user_style::Kit>) -> Result<[Rect; 4], String>
{
    let mut result = layout(view, motion, options)?;
    if let Some(style) = style {
        for (index, rect) in result.iter_mut().enumerate() {
            if let Some(surface) = style.surface(index, view, motion, options)? {
                *rect = surface.visual_rect;
            }
        }
    }
    Ok(result)
}

/// One mounted content surface for rendering and interaction, independent of style.
pub(crate) fn resolved_surface(view: Viewport, motion: &Snapshot, options: Options, index: usize)
    -> Result<super::user_style::Surface, String>
{
    if index==0&&super::panel_pages::enabled(){return super::panel_pages::surface(0,view,motion,options);}
    if let Some(kit) = super::user_style::selected()? {
        if let Some(surface) = kit.surface(index, view, motion, options)? { return Ok(surface); }
    }
    let rect = *layout(view, motion, options)?.get(index).ok_or("invalid panel index")?;
    let mpp = 1.3 / view.height;
    let safe = panel_shape(view, motion, options, index)?.safe_rectangle_m;
    let center = rect.center();
    Ok(super::user_style::Surface {
        origin: [(center[0]-view.width*0.5)*mpp, (view.height*0.5-center[1])*mpp, 0.],
        size: safe, scale: [1.;3], visual_rect: rect,
    })
}

/// Actual convex gemstone in table-origin metres. Unit outward plane normals
/// make optical intersections, flat shading and deformed mesh geometry agree.
pub(crate) struct GemShape {
    pub planes: [[f64; 4]; 26],
    pub vertices: Vec<Vertex>,
    pub dimensions_m: [f64; 3],
    pub safe_rectangle_m: [f64; 2],
    /// Blender's absorption density is expressed per source local unit.
    pub local_unit_m: f64,
}

/// Plane-only representation used by the per-pixel optical integrator. It is
/// the same solid as GemShape, without constructing vertices/triangles that
/// the ray tracer never consumes. Evaluation is bounded to 26 planes.
#[derive(Clone, Copy)]
pub(crate) struct OpticalShape {
    pub planes: [[f64; 4]; 26],
    pub dimensions_m: [f64; 3],
    pub safe_rectangle_m: [f64; 2],
    pub local_unit_m: f64,
}

/// Evaluate the shared Blender/Cardinal cut at its requested physical size.
/// The pavilion normals depend on the new aspect; simply stretching the
/// exported normals or existing vertex positions does not reproduce this cut.
/// Full-view expansion extends the face while retaining the normal panel cut
/// thickness. Contents and optical intersections consume this same shape.
pub(crate) fn panel_shape(view:Viewport, motion:&Snapshot, options:Options, index:usize) -> Result<OpticalShape,String> {
    let rect=*layout(view,motion,options)?.get(index).ok_or("invalid panel index")?;
    let mpp=1.3/view.height;
    let mut normal=*motion;normal.fullscreen=[0.;4];
    let baseline=layout(view,&normal,options)?[index];
    let unit=rect.width.min(rect.height).min(baseline.width.min(baseline.height))*mpp*0.5;
    optical_shape_with_unit(rect.width*mpp,rect.height*mpp,unit)
}

pub(crate) fn optical_shape(width_m: f64, height_m: f64) -> Result<OpticalShape, String> {
    optical_shape_with_unit(width_m,height_m,width_m.min(height_m)*0.5)
}

fn optical_shape_with_unit(width_m:f64,height_m:f64,local_unit_m:f64)->Result<OpticalShape,String> {
    if !width_m.is_finite() || !height_m.is_finite() || width_m<=0. || height_m<=0.
        || !local_unit_m.is_finite() || local_unit_m<=0. || local_unit_m>width_m.min(height_m)*0.5+1e-12 {
        return Err("gem dimensions and cut thickness must be positive and finite".into());
    }
    let minor=local_unit_m*2.;
    let half = [width_m / minor, height_m / minor];
    let mut planes = [[0.0; 4]; 26];
    planes[0] = [0.0, 0.0, 1.0, 0.30];
    planes[1] = [0.0, 0.0, -1.0, 0.85];
    for ring in 0..3 {
        for side in 0..8 {
            let angle = side as f64 * std::f64::consts::FRAC_PI_4
                + if ring == 2 {
                    std::f64::consts::FRAC_PI_8
                } else {
                    0.0
                };
            let (y, x) = angle.sin_cos();
            let extent = x.abs() * half[0] + y.abs() * half[1] - 0.18 * x.abs().min(y.abs());
            let slope = extent * 0.86 / (0.85 - 0.07);
            planes[2 + ring * 8 + side] = [
                x,
                y,
                match ring {
                    0 => 0.0,
                    1 => 0.31 / 0.30,
                    _ => -slope,
                },
                if ring == 2 {
                    extent + slope * 0.07
                } else {
                    extent
                },
            ];
        }
    }
    for plane in &mut planes {
        let length = dot(normal(*plane), normal(*plane)).sqrt();
        plane[3] = (plane[3] - 0.30 * plane[2]) * local_unit_m / length;
        for component in &mut plane[..3] {
            *component /= length;
        }
    }
    if !planes
        .iter()
        .flatten()
        .all(|component| component.is_finite())
    {
        return Err("gem dimensions exceed finite cut precision".into());
    }
    Ok(OpticalShape {
        planes,
        dimensions_m: [width_m, height_m, 1.15 * local_unit_m],
        safe_rectangle_m: [width_m - 0.31 * minor, height_m - 0.31 * minor],
        local_unit_m,
    })
}

pub(crate) fn shape(width_m: f64, height_m: f64) -> Result<GemShape, String> {
    let optical = optical_shape(width_m, height_m)?;
    let planes = optical.planes;
    let local_unit_m = optical.local_unit_m;
    let epsilon = local_unit_m * 2.0e-6;
    let mut points = Vec::<V>::new();
    for a in 0..24 {
        for b in a + 1..25 {
            for c in b + 1..26 {
                let [na, nb, nc] = [normal(planes[a]), normal(planes[b]), normal(planes[c])];
                let bc = cross(nb, nc);
                let determinant = dot(na, bc);
                if determinant.abs() < 1.0e-10 {
                    continue;
                }
                let ca = cross(nc, na);
                let ab = cross(na, nb);
                let p = std::array::from_fn(|i| {
                    (planes[a][3] * bc[i] + planes[b][3] * ca[i] + planes[c][3] * ab[i])
                        / determinant
                });
                if planes
                    .iter()
                    .any(|plane| dot(normal(*plane), p) > plane[3] + epsilon)
                {
                    continue;
                }
                if !points.iter().any(|q| {
                    let d = std::array::from_fn(|i| p[i] - q[i]);
                    dot(d, d) < (local_unit_m * 2.0e-5).powi(2)
                }) {
                    points.push(p);
                }
            }
        }
    }
    let mut vertices = Vec::with_capacity(76 * 3);
    for plane in &planes {
        let n = normal(*plane);
        let mut face: Vec<V> = points
            .iter()
            .copied()
            .filter(|point| (dot(n, *point) - plane[3]).abs() < local_unit_m * 3.0e-5)
            .collect();
        if face.len() < 3 {
            continue;
        }
        let center: V =
            std::array::from_fn(|i| face.iter().map(|p| p[i]).sum::<f64>() / face.len() as f64);
        let tangent = unit(cross(
            n,
            if n[2].abs() < 0.9 {
                [0., 0., 1.]
            } else {
                [0., 1., 0.]
            },
        ));
        let bitangent = cross(n, tangent);
        let angle = |p: V| {
            let d = std::array::from_fn(|i| p[i] - center[i]);
            dot(d, bitangent).atan2(dot(d, tangent))
        };
        face.sort_by(|a, b| angle(*a).total_cmp(&angle(*b)));
        for index in 1..face.len() - 1 {
            for position in [face[0], face[index], face[index + 1]] {
                vertices.push(Vertex {
                    position,
                    normal: n,
                });
            }
        }
    }
    if vertices.is_empty()
        || vertices
            .iter()
            .any(|v| v.position.iter().any(|n| !n.is_finite()))
    {
        return Err("requested gem dimensions did not produce a finite closed cut".into());
    }
    Ok(GemShape {
        planes,
        vertices,
        dimensions_m: optical.dimensions_m,
        safe_rectangle_m: optical.safe_rectangle_m,
        local_unit_m,
    })
}

/// Retain the authored material identity while resizing the actual solid.
/// The Blender material expresses density relative to the cut's local unit;
/// update attenuation distance alongside that unit, rather than changing ruby
/// concentration accidentally as an Origami panel changes its short side.
pub(crate) fn reshape(mesh: &PanelMesh, width_m: f64, height_m: f64) -> Result<PanelMesh, String> {
    let shape = shape(width_m, height_m)?;
    let old_local_unit = mesh.dimensions_m[0].min(mesh.dimensions_m[1]) * 0.5;
    let mut material = mesh.material.clone();
    material.thickness_m = shape.dimensions_m[2];
    material.attenuation_distance_m *= shape.local_unit_m / old_local_unit;
    Ok(PanelMesh {
        name: mesh.name.clone(),
        vertices: shape.vertices,
        dimensions_m: shape.dimensions_m,
        safe_rectangle_m: shape.safe_rectangle_m,
        material,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn viewport() -> Viewport {
        Viewport {
            width: 1000.0,
            height: 600.0,
            canvas_scale: 1.0,
        }
    }

    #[test]
    fn workstation_origami_matches_cardinal_default_open_rectangles() {
        let state = Snapshot {
            extensions: [1.0; 4],
            open: [true; 4],
            opening_order: [3, 4, 1, 2],
            ..Snapshot::default()
        };
        let r = layout(viewport(), &state, Options::default()).unwrap();
        assert_eq!(
            r,
            [
                Rect {
                    x: 209.0,
                    y: 9.0,
                    width: 582.0,
                    height: 180.0
                },
                Rect {
                    x: 209.0,
                    y: 411.0,
                    width: 582.0,
                    height: 180.0
                },
                Rect {
                    x: 9.0,
                    y: 9.0,
                    width: 200.0,
                    height: 582.0
                },
                Rect {
                    x: 791.0,
                    y: 9.0,
                    width: 200.0,
                    height: 582.0
                },
            ]
        );
    }

    #[test]
    fn workstation_origami_older_bottom_keeps_corners_when_sides_open_later() {
        let state = Snapshot {
            extensions: [1.0; 4],
            open: [true; 4],
            opening_order: [4, 1, 2, 3],
            ..Snapshot::default()
        };
        let r = layout(viewport(), &state, Options::default()).unwrap();
        assert_eq!(r[0].width, 582.0); // fixed-top variant does not claim corners
        assert_eq!(
            r[1],
            Rect {
                x: 9.0,
                y: 411.0,
                width: 982.0,
                height: 180.0
            }
        );
        assert_eq!(r[2].height, 402.0);
        assert_eq!(r[3].height, 402.0);
    }

    #[test]
    fn workstation_origami_closing_side_continuously_resizes_bottom() {
        let state = Snapshot {
            extensions: [1.0, 1.0, 0.5, 1.0],
            open: [true, true, false, true],
            opening_order: [3, 4, 1, 2],
            ..Snapshot::default()
        };
        let r = layout(viewport(), &state, Options::default()).unwrap();
        assert_eq!(r[0].width, 582.0);
        assert_eq!(r[1].x, 109.0);
        assert_eq!(r[1].width, 682.0);
    }

    #[test]
    fn workstation_origami_overview_reclaims_outer_width_and_swaps_upright_bounds() {
        let state = Snapshot {
            extensions: [1.0; 4],
            open: [true; 4],
            opening_order: [4, 1, 2, 3],
            ..Snapshot::default()
        };
        let v = Viewport {
            canvas_scale: 0.5,
            ..viewport()
        };
        let r = layout(v, &state, Options::default()).unwrap();
        assert_eq!(r[0].x, 368.0); // top keeps its existing horizontal span
        assert_eq!(r[0].y, 0.0);
        assert_eq!(r[1].y + r[1].height, v.height);
        assert_eq!(r[1].x, 0.0);
        assert_eq!(r[1].width, 1000.0); // bottom reclaims the entire visible width
        assert_eq!(r[2].x, 0.0); // overview reaches the physical screen edge
        assert_eq!(r[2].width, 100.0);
        assert_eq!(r[3].x, 900.0);
        assert_eq!(r[3].x + r[3].width, r[1].x + r[1].width);
        let swapped = layout(
            v,
            &state,
            Options {
                swap_sides: true,
                swap_horizontal: true,
                ..Options::default()
            },
        )
        .unwrap();
        for i in 0..4 {
            assert_eq!(swapped[i].x, 1000.0 - r[i].x - r[i].width);
            assert_eq!(swapped[i].y, 600.0 - r[i].y - r[i].height);
            assert_eq!(swapped[i].width, r[i].width);
            assert_eq!(swapped[i].height, r[i].height);
        }
    }

    #[test]
    fn overview_side_alignment_preserves_normal_widths() {
        for scale in [1.0, 0.61, 0.5] {
            let view = Viewport { canvas_scale: scale, ..viewport() };
            let alignment = ((1.0 - scale) / (1.0 - 0.61)).clamp(0.0, 1.0);
            for extension in [0.0, 0.25, 0.5, 1.0] {
                let state = Snapshot {
                    extensions: [extension; 4],
                    open: [extension > 0.0; 4],
                    ..Snapshot::default()
                };
                for swapped in [false, true] {
                    let rects = layout(view, &state, Options {
                        swap_sides: swapped, ..Options::default()
                    }).unwrap();
                    let side_width = view.width * scale * SIDE_FRACTION;
                    assert_eq!(rects[2].width, side_width);
                    assert_eq!(rects[3].width, side_width);
                    let left_x = (-side_width + (side_width + FACE_INSET) * extension)
                        * (1.0-alignment);
                    let normal_right = view.width - side_width * extension;
                    let right_x = normal_right + (view.width-side_width-normal_right)*alignment;
                    let expected = if swapped {
                        [view.width-left_x-side_width, view.width-right_x-side_width]
                    } else { [left_x, right_x] };
                    let centering = FACE_INSET * 0.5 * ((scale-0.61)/0.39).clamp(0.,1.);
                    let closed_inset = centering * (1.0-extension);
                    assert!((rects[2].x-(expected[0]-centering+if swapped {closed_inset} else {0.})).abs() < 1e-9);
                    assert!((rects[3].x-(expected[1]-centering+if swapped {0.} else {closed_inset})).abs() < 1e-9);
                    if scale <= 0.61 {
                        let mut hidden = state;
                        hidden.overview_hide = [1.0;4];
                        let parked=layout(view,&hidden,Options {swap_sides:swapped,..Options::default()}).unwrap();
                        for r in [parked[2],parked[3]] {
                            assert!(r.x+r.width <= 1e-9 || r.x >= view.width-1e-9);
                        }
                    }
                    if scale <= 0.61 {
                        for rect in [rects[2], rects[3]] {
                            assert!(rect.x >= -1e-9);
                            assert!(rect.x + rect.width <= view.width + 1e-9);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn overview_places_all_panels_at_their_outer_edges_for_every_normal_slide_pose() {
        for (width, height) in [(1280., 720.), (720., 1280.)] {
            for scale in [0.61, 0.5] {
                let view = Viewport { width, height, canvas_scale: scale };
                for (open, extensions) in [
                    ([false; 4], [0.; 4]),
                    ([true; 4], [1.; 4]),
                    ([false, true, true, false], [0.2, 0.7, 0.4, 0.9]),
                    ([true, false, false, true], [0.2, 0.7, 0.4, 0.9]),
                ] {
                    for opening_order in [[0; 4], [3, 4, 1, 2], [4, 1, 2, 3]] {
                        for slim in [[0.; 4], [0.25, 0.75, 0.5, 1.]] {
                            let state = Snapshot {
                                open, extensions, opening_order, slim,
                                left_width_scale: 1.5,
                                bottom_height_scale: 1.5,
                                ..Snapshot::default()
                            };
                            for swap_sides in [false, true] {
                                for swap_horizontal in [false, true] {
                                    let options = Options { swap_sides, swap_horizontal, ..Options::default() };
                                    let rects = layout(view, &state, options).unwrap();
                                    for edge in Edge::ALL {
                                        let i = edge as usize;
                                        let r = rects[i];
                                        let physical = match edge {
                                            Edge::Top if swap_horizontal => Edge::Bottom,
                                            Edge::Bottom if swap_horizontal => Edge::Top,
                                            Edge::Left if swap_sides => Edge::Right,
                                            Edge::Right if swap_sides => Edge::Left,
                                            _ => edge,
                                        };
                                        let outer = match physical {
                                            Edge::Top => r.y,
                                            Edge::Bottom => r.y + r.height - height,
                                            Edge::Left => r.x,
                                            Edge::Right => r.x + r.width - width,
                                        };
                                        assert!(outer.abs() < 1e-9, "{edge:?} {physical:?}: {r:?}");
                                        // Overview keeps normal scaled depth, including size/slim preferences.
                                        let (depth, expected) = match edge {
                                            Edge::Top => (r.height, height * scale * 0.3 * (1.-0.5*slim[i])),
                                            Edge::Bottom => (r.height, height * scale * 0.3 * 1.5 * (1.-0.5*slim[i])),
                                            Edge::Left => (r.width, width * scale * SIDE_FRACTION * 1.5 * (1.-0.5*slim[i])),
                                            Edge::Right => (r.width, width * scale * SIDE_FRACTION * (1.-0.5*slim[i])),
                                        };
                                        assert!((depth-expected).abs() < 1e-9);
                                        assert!(r.width > 0. && r.height > 0.);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn overview_hiding_parks_each_whole_panel_beyond_its_physical_edge() {
        for scale in [0.5, 0.61, 0.8, 0.95, 1.] {
            let view = Viewport { canvas_scale: scale, ..viewport() };
            for extensions in [[0.; 4], [1.; 4], [0.2, 0.7, 0.4, 0.9]] {
                let state = Snapshot { extensions, open: [true; 4], ..Snapshot::default() };
                for swap_sides in [false, true] {
                    for swap_horizontal in [false, true] {
                        let options = Options { swap_sides, swap_horizontal, ..Options::default() };
                        let visible = layout(view, &state, options).unwrap();
                        for edge in Edge::ALL {
                            let i = edge as usize;
                            let mut hidden = state;
                            hidden.overview_hide[i] = 1.;
                            let parked = layout(view, &hidden, options).unwrap();
                            let r = parked[i];
                            let outside = match edge {
                                Edge::Top if swap_horizontal => r.y >= view.height-1e-9,
                                Edge::Bottom if swap_horizontal => r.y+r.height <= 1e-9,
                                Edge::Left if swap_sides => r.x >= view.width-1e-9,
                                Edge::Right if swap_sides => r.x+r.width <= 1e-9,
                                Edge::Top => r.y+r.height <= 1e-9,
                                Edge::Bottom => r.y >= view.height-1e-9,
                                Edge::Left => r.x+r.width <= 1e-9,
                                Edge::Right => r.x >= view.width-1e-9,
                            };
                            assert!(outside, "{edge:?} at scale {scale}: {r:?}");
                            assert_eq!((r.width, r.height), (visible[i].width, visible[i].height));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn overview_origami_fits_translated_neighbors_and_reclaims_hidden_corners() {
        let view = Viewport { canvas_scale: 0.61, ..viewport() };
        for swap_sides in [false, true] {
            for swap_horizontal in [false, true] {
                let options = Options { swap_sides, swap_horizontal, ..Options::default() };
                // Inspect canonical edges after independently exercising both physical swaps.
                let canonical = |state: &Snapshot, options: Options| {
                    layout(view, state, options).unwrap().map(|mut r| {
                        if swap_sides { r.x = view.width-r.x-r.width; }
                        if swap_horizontal { r.y = view.height-r.y-r.height; }
                        r
                    })
                };
                let mut state = Snapshot {
                    open: [true; 4], extensions: [1.; 4],
                    opening_order: [3, 4, 1, 2],
                    ..Snapshot::default()
                };
                let side_owned = canonical(&state, options);
                for side in [2, 3] {
                    assert!(side_owned[side].y.abs() < 1e-9);
                    assert!((side_owned[side].height-view.height).abs() < 1e-9);
                }
                assert!((side_owned[1].x-(side_owned[2].x+side_owned[2].width)).abs() < 1e-9);
                assert!((side_owned[1].x+side_owned[1].width-side_owned[3].x).abs() < 1e-9);
                state.overview_hide[2] = 0.5;
                let partial = canonical(&state, options);
                assert!(partial[1].width > side_owned[1].width);
                assert!((partial[1].x-(partial[2].x+partial[2].width)).abs() < 1e-9);
                state.overview_hide[2] = 1.;
                state.overview_hide[3] = 1.;
                let wide = canonical(&state, options);
                assert!(wide[1].x.abs() < 1e-9);
                assert!((wide[1].width-view.width).abs() < 1e-9);
                // FixedTop keeps its authored horizontal span even as neighbors hide.
                assert!((wide[0].x-side_owned[0].x).abs() < 1e-9);
                assert!((wide[0].width-side_owned[0].width).abs() < 1e-9);

                state.overview_hide = [0.; 4];
                state.opening_order = [4, 1, 2, 3];
                let bottom_owned = canonical(&state, options);
                assert!(bottom_owned[1].x.abs() < 1e-9);
                assert!((bottom_owned[1].width-view.width).abs() < 1e-9);
                for side in [2, 3] {
                    assert!((bottom_owned[side].y+bottom_owned[side].height-bottom_owned[1].y).abs() < 1e-9);
                }
                state.overview_hide[1] = 0.5;
                let partial = canonical(&state, options);
                for side in [2, 3] { assert!(partial[side].height > bottom_owned[side].height); }
                state.overview_hide[1] = 1.;
                let tall = canonical(&state, options);
                for side in [2, 3] { assert!((tall[side].height-view.height).abs() < 1e-9); }

                state.overview_hide = [0.; 4];
                state.opening_order = [1, 4, 2, 3];
                let options = Options { fixed_top: false, ..options };
                let top_owned = canonical(&state, options);
                assert!(top_owned[0].x.abs() < 1e-9);
                assert!((top_owned[0].width-view.width).abs() < 1e-9);
                for side in [2, 3] {
                    assert!((top_owned[side].y-(top_owned[0].y+top_owned[0].height)).abs() < 1e-9);
                }
                state.overview_hide[0] = 1.;
                let tall = canonical(&state, options);
                for side in [2, 3] {
                    assert!(tall[side].y.abs() < 1e-9);
                    assert!((tall[side].height-view.height).abs() < 1e-9);
                }
            }
        }
    }

    #[test]
    fn overview_origami_geometry_is_continuous_at_native_zoom_and_the_old_threshold() {
        for (origami, fixed_top) in [(false, false), (true, false), (true, true)] {
            for open in [[true; 4], [false; 4]] {
                for overview_hide in [[0.; 4], [0.35, 0.65, 0.2, 0.7]] {
                    let state = Snapshot {
                        open, extensions: [0.2, 0.7, 0.4, 0.9], overview_hide,
                        opening_order: [4, 1, 2, 3], ..Snapshot::default()
                    };
                    let options = Options { origami, fixed_top, ..Options::default() };
                    for (from, to) in [(1., 1.-1e-6), (0.999001, 0.998999)] {
                        let before = layout(Viewport { canvas_scale: from, ..viewport() }, &state, options).unwrap();
                        let after = layout(Viewport { canvas_scale: to, ..viewport() }, &state, options).unwrap();
                        for i in 0..4 {
                            let a = before[i]; let b = after[i];
                            for (a,b) in [(a.x,b.x),(a.y,b.y),(a.width,b.width),(a.height,b.height)] {
                                assert!((a-b).abs() < 0.02, "{from} -> {to}: {a} -> {b}");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn overview_open_panels_move_outward_and_origami_lengths_never_contract() {
        for (options, opening_order) in [
            (Options::default(), [3, 4, 1, 2]),
            (Options::default(), [4, 1, 2, 3]),
            (Options { fixed_top: false, ..Options::default() }, [1, 4, 2, 3]),
        ] {
            let state = Snapshot {
                open: [true; 4], extensions: [1.; 4], opening_order,
                ..Snapshot::default()
            };
            let mut previous = layout(viewport(), &state, options).unwrap();
            for step in 1..=60 {
                let view = Viewport { canvas_scale: 1.-0.39*step as f64/60., ..viewport() };
                let next = layout(view, &state, options).unwrap();
                assert!(next[0].y <= previous[0].y+1e-9, "top moved inward at step {step}");
                assert!(next[1].y+next[1].height >= previous[1].y+previous[1].height-1e-9,
                    "bottom moved inward at step {step}");
                assert!(next[2].x <= previous[2].x+1e-9, "left moved inward at step {step}");
                assert!(next[3].x+next[3].width >= previous[3].x+previous[3].width-1e-9,
                    "right moved inward at step {step}");
                assert!(next[1].width >= previous[1].width-1e-9, "bottom shortened at step {step}");
                for side in [2, 3] {
                    assert!(next[side].height >= previous[side].height-1e-9,
                        "side {side} shortened at step {step}");
                }
                previous = next;
            }
            assert!(previous[0].y.abs() < 1e-9);
            assert!((previous[1].y+previous[1].height-viewport().height).abs() < 1e-9);
        }
    }

    #[test]
    fn overview_origami_fits_open_neighbors_on_every_intermediate_frame() {
        for scale in [0.922, 0.9, 0.8, 0.7] {
            let view = Viewport { canvas_scale: scale, ..viewport() };
            for swap_sides in [false, true] {
                for swap_horizontal in [false, true] {
                    for (fixed_top, opening_order, horizontal, top_owned) in [
                        (true, [3, 4, 1, 2], 1, false),
                        (true, [4, 1, 2, 3], 1, true),
                        (false, [1, 4, 2, 3], 0, true),
                    ] {
                        let state = Snapshot { open: [true; 4], extensions: [1.; 4], opening_order, ..Snapshot::default() };
                        let options = Options { fixed_top, swap_sides, swap_horizontal, ..Options::default() };
                        let r = layout(view, &state, options).unwrap().map(|mut r| {
                            if swap_sides { r.x = view.width-r.x-r.width; }
                            if swap_horizontal { r.y = view.height-r.y-r.height; }
                            r
                        });
                        if !top_owned {
                            assert!((r[horizontal].x-r[2].x-r[2].width).abs() < 1e-9);
                            assert!((r[horizontal].x+r[horizontal].width-r[3].x).abs() < 1e-9);
                        } else if horizontal == 1 {
                            for side in [2, 3] { assert!((r[side].y+r[side].height-r[1].y).abs() < 1e-9); }
                        } else {
                            for side in [2, 3] { assert!((r[side].y-r[0].y-r[0].height).abs() < 1e-9); }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn workstation_gesture_accepts_edges_rims_and_blank_faces() {
        let closed = Snapshot::default();
        assert_eq!(
            gesture(
                viewport(),
                &closed,
                Options::default(),
                [10., 300.],
                [36., 0.],
                1
            ),
            Some((Edge::Left, GestureAction::Open))
        );
        assert_eq!(
            gesture(
                viewport(),
                &closed,
                Options::default(),
                [10., 300.],
                [35., 0.],
                1
            ),
            None
        );
        assert_eq!(
            gesture(
                viewport(),
                &closed,
                Options::default(),
                [10., 300.],
                [36., 24.],
                1
            ),
            None
        );
        assert_eq!(
            gesture(
                viewport(),
                &closed,
                Options::default(),
                [500., 300.],
                [80., 0.],
                1
            ),
            None
        );
        let opened = Snapshot {
            extensions: [1.; 4],
            open: [true; 4],
            opening_order: [3, 4, 1, 2],
            ..closed
        };
        assert_eq!(
            gesture(
                viewport(),
                &opened,
                Options::default(),
                [500., 198.],
                [0., -36.],
                1
            ),
            Some((Edge::Top, GestureAction::Close))
        );
        assert_eq!(
            gesture(
                viewport(),
                &opened,
                Options::default(),
                [500., 100.],
                [0., -80.],
                1
            ),
            Some((Edge::Top, GestureAction::Close))
        );
        assert_eq!(
            gesture(
                viewport(),
                &opened,
                Options::default(),
                [f64::NAN, 0.],
                [0., 80.],
                1
            ),
            None
        );
    }

    #[test]
    fn workstation_gesture_maps_physical_edges_after_swaps_and_two_finger_expansion() {
        let options = Options {
            swap_sides: true,
            swap_horizontal: true,
            ..Options::default()
        };
        let closed = Snapshot::default();
        assert_eq!(
            gesture(viewport(), &closed, options, [995., 300.], [-40., 0.], 1),
            Some((Edge::Left, GestureAction::Open))
        );
        assert_eq!(
            gesture(viewport(), &closed, options, [995., 300.], [-40., 0.], 2),
            Some((Edge::Left, GestureAction::ToggleExpanded))
        );
        assert_eq!(
            gesture(viewport(), &closed, options, [500., 5.], [0., 40.], 2),
            Some((Edge::Bottom, GestureAction::ToggleExpanded))
        );
        assert_eq!(
            gesture(viewport(), &closed, options, [500., 595.], [0., -40.], 2),
            None
        );
    }

    #[test]
    fn face_swipes_close_and_edge_swipes_reopen_all_origami_panels() {
        use super::super::panel_motion::State;
        for scale in [1.0, 0.5] {
            for swapped in [false, true] {
                let view = Viewport {
                    canvas_scale: scale,
                    ..viewport()
                };
                let options = Options {
                    swap_sides: swapped,
                    swap_horizontal: swapped,
                    ..Options::default()
                };
                for edge in Edge::ALL {
                    let mut motion = State::default();
                    motion.set_all_open(true);
                    motion.advance(1.0);
                    let rect = layout(view, &motion.snapshot(), options).unwrap()[edge as usize];
                    let mut outward = match edge {
                        Edge::Left => [-60., 0.],
                        Edge::Right => [60., 0.],
                        Edge::Top => [0., -60.],
                        Edge::Bottom => [0., 60.],
                    };
                    if swapped {
                        outward = outward.map(|n| -n);
                    }
                    assert_eq!(
                        gesture(view, &motion.snapshot(), options, rect.center(), outward, 1),
                        Some((edge, GestureAction::Close))
                    );
                    motion.set_open(edge, false);
                    motion.advance(0.1);
                    assert!(motion.extension(edge) > 0. && motion.extension(edge) < 1.);
                    motion.advance(1.0);
                    assert_eq!(motion.extension(edge), 0.);
                    let start = if outward[0] < 0. {
                        [5., 300.]
                    } else if outward[0] > 0. {
                        [995., 300.]
                    } else if outward[1] < 0. {
                        [500., 5.]
                    } else {
                        [500., 595.]
                    };
                    assert_eq!(
                        gesture(
                            view,
                            &motion.snapshot(),
                            options,
                            start,
                            outward.map(|n| -n),
                            1
                        ),
                        Some((edge, GestureAction::Open))
                    );
                    motion.set_open(edge, true);
                    motion.advance(1.0);
                    assert_eq!(motion.extension(edge), 1.);
                }
            }
        }
    }

    #[test]
    fn workstation_optical_shape_matches_closed_mesh_halfspaces() {
        for [w, h] in [[0.96, 0.12], [0.3, 0.66], [0.96, 0.45]] {
            let optical = optical_shape(w, h).unwrap();
            let mesh = shape(w, h).unwrap();
            assert_eq!(optical.planes, mesh.planes);
            assert_eq!(optical.dimensions_m, mesh.dimensions_m);
            assert_eq!(optical.safe_rectangle_m, mesh.safe_rectangle_m);
            assert_eq!(optical.local_unit_m, mesh.local_unit_m);
        }
    }

    #[test]
    fn workstation_resized_gems_are_closed_with_outward_facets_at_phone_aspects() {
        use std::collections::BTreeMap;
        for [width, height] in [
            [0.96, 0.45],
            [0.3, 0.66],
            [0.4, 0.3],
            [0.96, 0.12],
            [0.13, 1.2],
            [2.8, 0.2],
            [0.3, 0.3],
            [0.001, 0.01],
        ] {
            let gem = shape(width, height).unwrap();
            let mut edges = BTreeMap::<([u64; 3], [u64; 3]), usize>::new();
            let mut volume = 0.0;
            for triangle in gem.vertices.chunks_exact(3) {
                let [a, b, c] = [
                    triangle[0].position,
                    triangle[1].position,
                    triangle[2].position,
                ];
                let ab = std::array::from_fn(|i| b[i] - a[i]);
                let ac = std::array::from_fn(|i| c[i] - a[i]);
                assert!(dot(cross(ab, ac), triangle[0].normal) > 0.0);
                volume += dot(a, cross(b, c)) / 6.0;
                for (a, b) in [(a, b), (b, c), (c, a)] {
                    let (a, b) = (a.map(f64::to_bits), b.map(f64::to_bits));
                    let edge = if a < b { (a, b) } else { (b, a) };
                    *edges.entry(edge).or_default() += 1;
                }
                for vertex in triangle {
                    assert!(
                        gem.planes
                            .iter()
                            .all(|p| dot(normal(*p), vertex.position) <= p[3] + 1.0e-9)
                    );
                }
            }
            assert!(volume > 0.0);
            assert!(
                edges.values().all(|n| *n == 2),
                "open or nonmanifold resized gem {width}x{height}"
            );
            assert!((gem.dimensions_m[2] - width.min(height) * 0.575).abs() < 1.0e-12);
        }
    }
}

#[cfg(test)] mod mobile_layout_tests {
    use super::*;use super::super::panel_motion::MobilePage;
    #[test] fn one_fullscreen_panel_in_portrait_and_landscape_without_hidden_rims() {
        for [width,height] in [[390.,844.],[844.,390.],[1024.,1366.]] {
            let view=Viewport{width,height,canvas_scale:0.5};
            for page in [MobilePage::Timeline,MobilePage::Panel(Edge::Top),MobilePage::Panel(Edge::Bottom),MobilePage::Panel(Edge::Left),MobilePage::Panel(Edge::Right)] {
                let s=Snapshot{mobile_page:Some(page),extensions:[1.;4],open:[true;4],..Snapshot::default()};
                let r=layout(view,&s,Options{swap_sides:true,swap_horizontal:true,..Options::default()}).unwrap();
                for (i,p) in r.iter().enumerate() {assert!(p.width>0.&&p.height>0.);if page==MobilePage::Panel(Edge::ALL[i]) {
                    assert_eq!(*p,Rect{x:0.,y:0.,width,height});
                }else{assert!(p.x+p.width<0.&&p.y+p.height<0.);}}
            }
        }
    }
    #[test] fn desktop_layout_is_unchanged_when_mobile_selection_is_absent() {
        let s=Snapshot{extensions:[1.;4],open:[true;4],opening_order:[3,4,1,2],..Snapshot::default()};
        let r=layout(Viewport{width:1000.,height:600.,canvas_scale:1.},&s,Options::default()).unwrap();
        assert_eq!(r[0],Rect{x:209.,y:9.,width:582.,height:180.});
        assert_eq!(r[1],Rect{x:209.,y:411.,width:582.,height:180.});
    }
}

#[cfg(test)]
mod fullscreen_tests {
    use super::*;
    #[test]
    fn panel_cycle_visits_slim_three_quarter_full_and_restores_all_edges_and_swaps() {
        for (width,height) in [(1280.,720.),(720.,1280.)] {
            for swap_sides in [false,true] { for swap_horizontal in [false,true] {
                let view=Viewport{width,height,canvas_scale:1.};
                let options=Options{swap_sides,swap_horizontal,..Default::default()};
                let mut motion=super::super::panel_motion::State::default();
                motion.set_all_open(true);motion.advance(1.);
                let original=layout(view,&motion.snapshot(),options).unwrap();
                for edge in Edge::ALL {
                    motion.cycle_panel_view(edge);motion.advance(1.);
                    assert_eq!(motion.panel_view(),"slim");
                    let compact=layout(view,&motion.snapshot(),options).unwrap()[edge as usize];
                    let normal=original[edge as usize];
                    if matches!(edge,Edge::Top|Edge::Bottom) {
                        assert!((compact.height-normal.height*0.5).abs()<1e-6);
                        assert!((compact.width-normal.width).abs()<1e-6);
                    } else {
                        assert!((compact.width-normal.width*0.5).abs()<1e-6);
                    }
                    motion.cycle_panel_view(edge);motion.advance(1.);
                    assert_eq!(motion.panel_view(),"three-quarter");
                    assert!((motion.snapshot().fullscreen[edge as usize]-0.75).abs()<1e-6);
                    motion.cycle_panel_view(edge);motion.advance(1.);
                    assert_eq!(motion.panel_view(),"fullscreen");
                    assert_eq!(layout(view,&motion.snapshot(),options).unwrap()[edge as usize],Rect{x:0.,y:0.,width,height});
                    motion.cycle_panel_view(edge);motion.advance(1.);
                    assert_eq!(motion.panel_view(),"normal");
                    assert_eq!(layout(view,&motion.snapshot(),options).unwrap(),original);
                }
            }}
        }
    }
    #[test]
    fn full_gem_views_fill_resized_viewports_and_restore_exact_layout(){
        for (width,height) in [(1280.,720.),(720.,1280.),(2400.,1000.)] {
            for swap in [false,true] {
                let view=Viewport{width,height,canvas_scale:1.};
                let options=Options{swap_sides:swap,swap_horizontal:swap,..Default::default()};
                let mut s=super::super::panel_motion::State::default();s.set_all_open(true);
                for _ in 0..300{s.advance(1./60.);}
                s.advance(1.);
                let original=layout(view,&s.snapshot(),options).unwrap();
                for edge in Edge::ALL {
                    s.set_fullscreen(edge,true);for _ in 0..300{s.advance(1./60.);}
                    let r=layout(view,&s.snapshot(),options).unwrap();
                    assert_eq!(r[edge as usize],Rect{x:0.,y:0.,width,height});
                    for other in Edge::ALL.into_iter().filter(|e|*e!=edge) {
                        let r=r[other as usize];
                        assert!(r.x+r.width<=0. || r.x>=width || r.y+r.height<=0. || r.y>=height);
                    }
                }
                s.set_fullscreen(Edge::Right,false);for _ in 0..300{s.advance(1./60.);}
                assert_eq!(layout(view,&s.snapshot(),options).unwrap(),original);
            }
        }
    }
}

#[cfg(test)] mod fullscreen_quality_tests {
 use super::*;
 #[test] fn full_views_keep_normal_bevel_depth_and_content_margins(){
  for (width,height) in [(1280.,720.),(720.,1280.)] {
   let view=Viewport{width,height,canvas_scale:1.};let options=Options::default();
   let mut motion=super::super::panel_motion::State::default();motion.set_all_open(true);motion.advance(1.);
   for edge in Edge::ALL {
    let index=edge as usize;
    let normal=panel_shape(view,&motion.snapshot(),options,index).unwrap();
    motion.set_fullscreen(edge,true);motion.advance(1.);
    let full=panel_shape(view,&motion.snapshot(),options,index).unwrap();
    assert!((full.local_unit_m-normal.local_unit_m).abs()<1e-12);
    assert_eq!(full.dimensions_m[2],normal.dimensions_m[2]);
    let surface=resolved_surface(view,&motion.snapshot(),options,index).unwrap();
    assert_eq!(surface.size,full.safe_rectangle_m);
    assert!((full.dimensions_m[0]-full.safe_rectangle_m[0]-(normal.dimensions_m[0]-normal.safe_rectangle_m[0])).abs()<1e-12);
    motion.set_fullscreen(edge,false);motion.advance(1.);
   }
  }
 }
}

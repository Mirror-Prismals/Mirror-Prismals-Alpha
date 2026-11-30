//! Pure panel placement shared by the built-in UI and reloadable module.
//! AGENTS: Editing this file does not authorize hot reloading. Use ./Build.command
//! unless the user explicitly asks to use the hot-reload workflow.
//! No host state, graphics, audio, or filesystem access.
use super::panel_motion::{Edge, Snapshot};

pub(super) const SIDE_FRACTION: f64 = 0.2;
const HORIZONTAL_FRACTION: f64 = 0.3;
pub(super) const FACE_INSET: f64 = 18.0;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Viewport {
    pub width: f64,
    pub height: f64,
    /// Cardinal's native view is 1; overview reduces the centered design canvas.
    pub canvas_scale: f64,
}

impl Viewport {
    /// Control dimensions follow the same height-based projection as the panels.
    /// Keep overview zoom separate from window sizing: it also drives navigation.
    pub(crate) fn ui_scale(self) -> f64 {
        if cfg!(target_os="ios") {self.canvas_scale}
        else {self.canvas_scale * self.height / 720.}
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum AdaptiveSpan {
    #[default]
    Off,
    Both,
    Top,
    Bottom,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Options {
    pub origami: bool,
    pub fixed_top: bool,
    pub adaptive_span: AdaptiveSpan,
    pub swap_sides: bool,
    pub swap_horizontal: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            origami: true,
            fixed_top: true,
            adaptive_span: AdaptiveSpan::Off,
            swap_sides: false,
            swap_horizontal: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub(crate) fn center(self) -> [f64; 2] {
        [self.x + self.width * 0.5, self.y + self.height * 0.5]
    }
}

fn horizontal_owns(snapshot: &Snapshot, options: Options, horizontal: Edge, side: Edge) -> bool {
    if horizontal == Edge::Top && options.fixed_top {
        return false;
    }
    let horizontal_order = snapshot.opening_order[horizontal as usize];
    let side_order = snapshot.opening_order[side as usize];
    side_order == 0 || (horizontal_order != 0 && horizontal_order < side_order)
}

fn adapts(options: Options, horizontal: Edge) -> bool {
    options.adaptive_span == AdaptiveSpan::Both
        || matches!(
            (horizontal, options.adaptive_span),
            (Edge::Top, AdaptiveSpan::Top) | (Edge::Bottom, AdaptiveSpan::Bottom)
        )
}

/// Same edge rectangles used by Cardinal's material renderer and pointer
/// bounds. Order is top, bottom, left, right, even when physical edges swap.
pub(crate) fn layout(
    viewport: Viewport,
    snapshot: &Snapshot,
    options: Options,
) -> Result<[Rect; 4], String> {
    if !snapshot.preamp_split.is_finite() || !(0. ..=1.).contains(&snapshot.preamp_split) || !viewport.width.is_finite()
        || !viewport.height.is_finite()
        || !(1.0..=1.0e6).contains(&viewport.width)
        || !(1.0..=1.0e6).contains(&viewport.height)
        || !viewport.canvas_scale.is_finite()
        || !(0.01..=1.0).contains(&viewport.canvas_scale)
        || snapshot
            .extensions
            .iter()
            .chain(&snapshot.overview_hide)
            .chain(&snapshot.slim)
            .any(|n| !n.is_finite() || !(0.0..=1.0).contains(n))
        || snapshot.fullscreen.iter().any(|p|!p.is_finite() || !(0. ..=1.).contains(p))
        || snapshot.fullscreen.iter().sum::<f64>()>1.+1.0e-6
        || !snapshot.mobile_progress.is_finite()
        || !(0.0..=1.0).contains(&snapshot.mobile_progress)
        || !snapshot.left_width_scale.is_finite()
        || !(1.0..=1.5).contains(&snapshot.left_width_scale)
        || !snapshot.bottom_height_scale.is_finite()
        || !(1.0..=1.5).contains(&snapshot.bottom_height_scale)
    {
        return Err("invalid workstation Origami viewport or motion snapshot".into());
    }
    if let Some(page) = snapshot.mobile_page { return Ok(mobile_rects(viewport,page,snapshot.mobile_progress)); }
    let width = viewport.width;
    let height = viewport.height;
    let design_width = width * viewport.canvas_scale;
    let design_height = height * viewport.canvas_scale;
    let origin_x = (width - design_width) * 0.5;
    let origin_y = (height - design_height) * 0.5;
    let [top, bottom, left, right] = snapshot.extensions;
    let left_width = design_width * SIDE_FRACTION * snapshot.left_width_scale * (1. - 0.5 * snapshot.slim[2]);
    let right_width = design_width * SIDE_FRACTION * (1. - 0.5 * snapshot.slim[3]);
    let top_height = design_height * HORIZONTAL_FRACTION * (1. - 0.5 * snapshot.slim[0]);
    let bottom_height = design_height * HORIZONTAL_FRACTION * snapshot.bottom_height_scale * (1. - 0.5 * snapshot.slim[1]);
    let native_left_width = width * SIDE_FRACTION * snapshot.left_width_scale * (1. - 0.5 * snapshot.slim[2]);
    let native_right_width = width * SIDE_FRACTION * (1. - 0.5 * snapshot.slim[3]);
    let native_top_height = height * HORIZONTAL_FRACTION * (1. - 0.5 * snapshot.slim[0]);
    let native_bottom_height = height * HORIZONTAL_FRACTION * snapshot.bottom_height_scale * (1. - 0.5 * snapshot.slim[1]);
    let normal_top_y = -native_top_height + (FACE_INSET + native_top_height) * top;
    let normal_bottom_y = height - native_bottom_height * bottom;
    let overview_alignment = ((1.0 - viewport.canvas_scale) / (1.0 - 0.61)).clamp(0.0, 1.0);
    let blend = |normal: f64, overview: f64| normal + (overview - normal) * overview_alignment;
    // Overview keeps the panel depth and restores the normal slide on return.
    // Start at native bounds: re-evaluating them on the shrinking centered
    // canvas first would briefly move open panels inward and shorten Origami.
    // The right/bottom outer edge stays anchored while its thickness scales.
    let top_y = blend(normal_top_y, 0.0);
    let bottom_y = blend(normal_bottom_y, height - native_bottom_height)
        + (native_bottom_height - bottom_height);
    let normal_left_x = -native_left_width + (FACE_INSET + native_left_width) * left;
    let normal_right_x = width - native_right_width * right;
    let left_x = blend(normal_left_x, 0.0);
    let right_x = blend(normal_right_x, width - native_right_width)
        + (native_right_width - right_width);
    let top_y = top_y - (top_y + top_height).max(0.0) * snapshot.overview_hide[0];
    let bottom_y = bottom_y + (height - bottom_y).max(0.0) * snapshot.overview_hide[1];
    let left_x = left_x - (left_x + left_width).max(0.0) * snapshot.overview_hide[2];
    let right_x = right_x + (width - right_x).max(0.0) * snapshot.overview_hide[3];

    let span = |edge: Edge| {
        let fixed = || {
            let start = origin_x + FACE_INSET + left_width;
            let end = (origin_x + design_width - right_width).max(start + 1.0);
            (start, end)
        };
        if options.origami && options.fixed_top && edge == Edge::Top {
            return fixed();
        }
        let adaptive = options.origami || adapts(options, edge);
        if !adaptive {
            return fixed();
        }
        let left_owns = options.origami && horizontal_owns(snapshot, options, edge, Edge::Left);
        let right_owns = options.origami && horizontal_owns(snapshot, options, edge, Edge::Right);
        let left_state = if left_owns { 0.0 } else { left };
        let right_state = if right_owns { 0.0 } else { right };
        let start = FACE_INSET + native_left_width * left_state;
        let end = (width - native_right_width * right_state).max(start + 1.0);
        if options.origami && (overview_alignment > 0.0
            || snapshot.overview_hide[2] > 0.0 || snapshot.overview_hide[3] > 0.0) {
            // Fit the moving neighbor on this frame. Keep only the native
            // bevel gap while a side is retracted; fading that gap preserves
            // the exact native endpoint without delaying the overview fit.
            let start = if left_owns { FACE_INSET * (1.0 - overview_alignment) }
                else { left_x + left_width + FACE_INSET * (1.0 - left) * (1.0 - overview_alignment) };
            let end = if right_owns { width } else { right_x };
            let start = start.clamp(0.0, width);
            return (start, end.clamp(0.0, width).max(start + 1.0));
        }
        let left_yields = if options.origami { left_owns } else { !snapshot.open[2] };
        let right_yields = if options.origami { right_owns } else { !snapshot.open[3] };
        let outer_start = if left_yields { 0.0 } else { (left_x + left_width).clamp(0.0, width) };
        let outer_end = if right_yields { width } else { right_x.clamp(0.0, width) };
        let start = blend(start, outer_start);
        (start, blend(end, outer_end).max(start + 1.0))
    };
    let (top_left, top_right) = span(Edge::Top);
    let (bottom_left, bottom_right) = span(Edge::Bottom);
    let mut result = [
        Rect {
            x: top_left,
            y: top_y,
            width: top_right - top_left,
            height: top_height,
        },
        Rect {
            x: bottom_left,
            y: bottom_y,
            width: bottom_right - bottom_left,
            height: bottom_height,
        },
        Rect {
            x: left_x,
            y: origin_y + FACE_INSET,
            width: left_width,
            height: (design_height - FACE_INSET).max(1.0),
        },
        Rect {
            x: right_x,
            y: origin_y + FACE_INSET,
            width: right_width,
            height: (design_height - FACE_INSET).max(1.0),
        },
    ];
    for edge in [Edge::Left, Edge::Right] {
        let index = edge as usize;
        let adaptive_overview = !snapshot.open[index]
            && (adapts(options, Edge::Top) || adapts(options, Edge::Bottom));
        if !options.origami && !adaptive_overview {
            continue;
        }
        let top_owns = if options.origami {
            horizontal_owns(snapshot, options, Edge::Top, edge)
        } else {
            adapts(options, Edge::Top)
        };
        let bottom_owns = if options.origami {
            horizontal_owns(snapshot, options, Edge::Bottom, edge)
        } else {
            adapts(options, Edge::Bottom)
        };
        let rect = &mut result[index];
        if options.origami {
            let base_top = FACE_INSET * (1.0 - overview_alignment);
            let fit_top = if top_owns { base_top.max(top_y + top_height) } else { base_top };
            let fit_bottom = if bottom_owns { height.min(bottom_y) } else { height };
            rect.y = fit_top;
            rect.height = (fit_bottom - fit_top).max(1.0);
            continue;
        }
        let native_side_top = if options.origami { FACE_INSET } else { rect.y };
        let native_side_bottom = if options.origami { height } else { rect.y + rect.height };
        let fit_top = if options.origami && top_owns {
            native_side_top.max(normal_top_y + native_top_height)
        } else {
            native_side_top
        };
        let fit_bottom = if options.origami && bottom_owns {
            native_side_bottom.min(normal_bottom_y)
        } else {
            native_side_bottom
        };
        let overview_top = if top_owns { (top_y + top_height).clamp(0.0, height) } else { 0.0 };
        let overview_bottom = if bottom_owns { bottom_y.clamp(0.0, height) } else { height };
        rect.y = blend(fit_top, overview_top);
        rect.height = blend((fit_bottom - fit_top).max(1.0), (overview_bottom - overview_top).max(1.0));
    }
    for edge in Edge::ALL {
        let index = edge as usize;
        let rect = &mut result[index];
        // Reflect bounds, never the geometry or upright panel contents.
        if options.swap_sides {
            rect.x = width - rect.x - rect.width;
        }
        if options.swap_horizontal {
            rect.y = height - rect.y - rect.height;
        }
    }
    // Center the complete desktop assembly; preserve every inter-panel gap.
    let centering=FACE_INSET*0.5*((viewport.canvas_scale-0.61)/0.39).clamp(0.,1.);
    for (i,rect) in result.iter_mut().enumerate() {let shift=centering*(1.-snapshot.overview_hide[i]);rect.x-=shift;rect.y-=shift;}
    // Only compensate the right/bottom closed endpoint for the assembly's
    // centering inset. Keep the existing extension curve and open placement;
    // never derive an extra displacement from the panel's animated position.
    for (i,rect) in result.iter_mut().enumerate() {
        let inset=centering*(1.-snapshot.overview_hide[i])*(1.-snapshot.extensions[i]);
        let physical=match Edge::ALL[i] {
            Edge::Left if options.swap_sides=>Edge::Right,
            Edge::Right if options.swap_sides=>Edge::Left,
            Edge::Top if options.swap_horizontal=>Edge::Bottom,
            Edge::Bottom if options.swap_horizontal=>Edge::Top,
            edge=>edge,
        };
        match physical {
            Edge::Bottom=>rect.y+=inset,
            Edge::Right=>rect.x+=inset,
            _=>{},
        }
    }
    // Blend from the ordinary Origami layout. The selected panel grows into
    // the viewport while its neighbors park outside it; open/size preferences
    // survive the return. Do this after swaps so the full view stays upright.
    let total=snapshot.fullscreen.iter().sum::<f64>();
    if total>0. {
        let full=Rect{x:0.,y:0.,width,height};
        for i in 0..4 {
            let base=result[i];
            let physical=match Edge::ALL[i] {
                Edge::Left if options.swap_sides=>Edge::Right,
                Edge::Right if options.swap_sides=>Edge::Left,
                Edge::Top if options.swap_horizontal=>Edge::Bottom,
                Edge::Bottom if options.swap_horizontal=>Edge::Top,
                e=>e,
            };
            let mut parked=base;
            match physical {
                Edge::Top=>parked.y=-base.height-32.,
                Edge::Bottom=>parked.y=height+32.,
                Edge::Left=>parked.x=-base.width-32.,
                Edge::Right=>parked.x=width+32.,
            }
            let own=snapshot.fullscreen[i];
            let other=total-own;
            let (from,to,t)=(base,full,own);
            let park=other.min(1.);
            result[i]=Rect {
                x:from.x+(to.x-from.x)*t+(parked.x-base.x)*park,
                y:from.y+(to.y-from.y)*t+(parked.y-base.y)*park,
                width:from.width+(to.width-from.width)*t,
                height:from.height+(to.height-from.height)*t,
            };
        }
    }
    Ok(result)
}

fn split_width(view:Viewport,motion:&Snapshot,width:f64)->f64 {
    if motion.mobile_page.is_some() || motion.fullscreen.iter().any(|p|*p>0.) {return 0.;}
    ((view.width*view.canvas_scale*SIDE_FRACTION*motion.left_width_scale+8.*view.canvas_scale)*motion.preamp_split.clamp(0.,1.)).min((width-160.*view.canvas_scale).max(0.))
}
pub(crate) fn preamp_rect(view:Viewport,motion:&Snapshot,options:Options)->Result<Rect,String>{
    let mut unsplit=*motion;unsplit.preamp_split=0.;
    let bottom=layout(view,&unsplit,options)?[1];
    let width=split_width(view,motion,bottom.width);
    Ok(Rect{x:bottom.x,y:bottom.y,width,height:bottom.height})
}

/// Positive-sized offscreen slots keep every existing authored control/layout
/// transform finite. Render admission separately disables hidden solids.
fn mobile_rects(view: Viewport, page: super::panel_motion::MobilePage, progress:f64) -> [Rect;4] {
    std::array::from_fn(|i| {
        if page==super::panel_motion::MobilePage::Panel(Edge::ALL[i]) {
            let travel=1.-progress.clamp(0.,1.);
            let (x,y)=match Edge::ALL[i] {Edge::Top=>(0.,-view.height*travel),Edge::Bottom=>(0.,view.height*travel),Edge::Left=>(-view.width*travel,0.),Edge::Right=>(view.width*travel,0.)};
            Rect{x,y,width:view.width,height:view.height}
        } else {
            Rect{x:-(i as f64+2.)*view.width,y:-2.*view.height,width:view.width,height:view.height}
        }
    })
}


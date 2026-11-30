//! Versioned POD boundary. Never pass Rust state, allocations, or callbacks.
use super::{panel_layout_core::{self, AdaptiveSpan, Options, Rect, Viewport},
    panel_motion::{Edge, MobilePage, Snapshot}};

pub const VERSION: u32 = 1;
pub const SYMBOL: &[u8] = b"wormwood_ui_layout_v1\0";
pub const fn fingerprint(bytes: &[u8]) -> u64 {
    let mut hash = 14695981039346656037u64;
    let mut i = 0;
    while i < bytes.len() { hash ^= bytes[i] as u64; hash = hash.wrapping_mul(1099511628211); i += 1; }
    hash
}
pub const CONTRACT: u64 = fingerprint(include_bytes!("ReloadProtocol.rs"));
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Request {
    pub contract: u64,
    pub operation: u32,
    pub flags: u32,
    pub viewport: [f64; 3],
    pub extensions: [f64; 4],
    pub slim: [f64; 4],
    pub fullscreen: [f64; 4],
    pub overview_hide: [f64; 4],
    pub opening_order: [u64; 4],
    pub scales: [f64; 4],
    pub open: [u32; 4],
    pub mobile: u32,
    pub adaptive: u32,
}
#[repr(C)]
#[derive(Default)]
pub struct Reply { pub rects: [[f64; 4]; 4] }
pub type Entry = unsafe extern "C" fn(u32, *const Request, *mut Reply) -> i32;
impl Request {
    pub(crate) fn new(v: Viewport, s: &Snapshot, o: Options, preamp: bool) -> Self {
        Self { contract: CONTRACT, operation: u32::from(preamp),
            flags: u32::from(o.origami) | (u32::from(o.fixed_top)<<1) |
                (u32::from(o.swap_sides)<<2) | (u32::from(o.swap_horizontal)<<3),
            viewport: [v.width,v.height,v.canvas_scale], extensions: s.extensions, slim: s.slim,
            fullscreen: s.fullscreen, overview_hide:s.overview_hide, opening_order:s.opening_order,
            scales:[s.left_width_scale,s.bottom_height_scale,s.mobile_progress,s.preamp_split],
            open:s.open.map(u32::from), mobile:match s.mobile_page {
                None=>0,Some(MobilePage::Timeline)=>1,Some(MobilePage::Panel(e))=>e as u32+2 },
            adaptive:match o.adaptive_span {AdaptiveSpan::Off=>0,AdaptiveSpan::Both=>1,AdaptiveSpan::Top=>2,AdaptiveSpan::Bottom=>3} }
    }
    pub fn evaluate(&self) -> Result<Reply, String> {
        if self.contract != CONTRACT || self.operation>1 || self.flags>15 || self.mobile>5 || self.adaptive>3 || self.open.iter().any(|x|*x>1) {
            return Err("unsupported UI reload request".into());
        }
        let v=Viewport{width:self.viewport[0],height:self.viewport[1],canvas_scale:self.viewport[2]};
        let s=Snapshot{slim:self.slim,extensions:self.extensions,fullscreen:self.fullscreen,overview_hide:self.overview_hide,
            opening_order:self.opening_order,open:self.open.map(|x|x==1),left_width_scale:self.scales[0],
            bottom_height_scale:self.scales[1],mobile_progress:self.scales[2],preamp_split:self.scales[3],
            mobile_page:match self.mobile {0=>None,1=>Some(MobilePage::Timeline),n=>Some(MobilePage::Panel(Edge::ALL[(n-2) as usize]))}};
        let o=Options{origami:self.flags&1!=0,fixed_top:self.flags&2!=0,swap_sides:self.flags&4!=0,swap_horizontal:self.flags&8!=0,
            adaptive_span:match self.adaptive {0=>AdaptiveSpan::Off,1=>AdaptiveSpan::Both,2=>AdaptiveSpan::Top,_=>AdaptiveSpan::Bottom}};
        let rects=if self.operation==0 {panel_layout_core::layout(v,&s,o)?} else {[panel_layout_core::preamp_rect(v,&s,o)?;4]};
        Ok(Reply{rects:rects.map(|r|[r.x,r.y,r.width,r.height])})
    }
}
impl Reply {
    pub(crate) fn checked(&self, preamp: bool) -> Option<[Rect;4]> {
        self.rects.iter().all(|r|r.iter().all(|n|n.is_finite() && n.abs()<=1.0e8)
            && r[2]>=if preamp {0.} else {1.0e-9} && r[3]>0.)
            .then(||self.rects.map(|r|Rect{x:r[0],y:r[1],width:r[2],height:r[3]}))
    }
}

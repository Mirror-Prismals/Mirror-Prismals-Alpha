//! Shared desktop virtual-pointer policy. The adapter performs cursor capture
//! and draws the returned indicator; it must not reinterpret the thresholds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct EdgePointer {
    pub capture: bool,
    pub visible: bool,
    pub anchor: [f64; 2],
    pub overflow: [f64; 2],
}
pub(crate) fn edge_pointer(position: [f64; 2], size: [f64; 2],
    pointer_mode: bool, focused: bool, menu_visible: bool, captured: bool) -> EdgePointer {
    let size = size.map(|v| if v.is_finite() { v.max(1.) } else { 1. });
    let valid = position.iter().all(|v| v.is_finite());
    let p = if valid { position } else { [0.; 2] };
    let margin = if captured { 6. } else { 2. };
    let edge = p[0] <= margin || p[1] <= margin || p[0] >= size[0]-margin || p[1] >= size[1]-margin;
    let capture = valid && pointer_mode && focused && !menu_visible && edge;
    let anchor = [p[0].clamp(0.,size[0]),p[1].clamp(0.,size[1])];
    let overflow = [p[0]-anchor[0],p[1]-anchor[1]];
    EdgePointer { capture, visible: capture && overflow != [0.; 2], anchor, overflow }
}

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn parity_pointer_can_leave_each_edge_and_return() {
        for p in [[-12.,50.],[112.,50.],[50.,-12.],[50.,112.]] {
            let out=edge_pointer(p,[100.;2],true,true,false,false);
            assert!(out.capture && out.visible);
            assert_eq!([out.anchor[0]+out.overflow[0],out.anchor[1]+out.overflow[1]],p);
            assert!(!edge_pointer([50.;2],[100.;2],true,true,false,true).capture);
        }
    }
    #[test] fn parity_pointer_releases_for_menu_focus_loss_and_game_input() {
        for (pointer,focus,menu) in [(true,true,true),(true,false,false),(false,true,false)] {
            let out=edge_pointer([-20.;2],[100.;2],pointer,focus,menu,true);
            assert!(!out.capture && !out.visible);
        }
    }
    #[test] fn parity_pointer_uses_hysteresis_and_rejects_nonfinite_input() {
        assert!(!edge_pointer([4.,50.],[100.;2],true,true,false,false).capture);
        assert!(edge_pointer([4.,50.],[100.;2],true,true,false,true).capture);
        assert!(!edge_pointer([f64::NAN,0.],[100.;2],true,true,false,true).capture);
    }
}

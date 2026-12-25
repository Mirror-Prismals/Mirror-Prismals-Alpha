//! A reveal owns only a panel it opened. Timers live outside the rendered
//! motion snapshot so stationary pointer frames can accumulate dwell time.
use super::{Edge, Motion, Viewport};
use crate::workstation::panel_layout::{self, Options};

#[derive(Default)]
pub(super) struct Hover {
    overview: bool,
    candidate: Option<Edge>,
    dwell: f64,
    revealed: Option<Edge>,
    opened_expanded: bool,
    away: f64,
    suppressed: Option<Edge>,
}

pub(super) fn logical(edge: Edge, options: Options) -> Edge {
    match edge {
        Edge::Left if options.swap_sides => Edge::Right,
        Edge::Right if options.swap_sides => Edge::Left,
        Edge::Top if options.swap_horizontal => Edge::Bottom,
        Edge::Bottom if options.swap_horizontal => Edge::Top,
        _ => edge,
    }
}

impl Hover {
    pub(super) fn set_mode(&mut self, motion: &mut Motion, overview: bool) {
        if self.overview != overview {
            self.cancel(motion);
            self.overview = overview;
        }
    }

    fn visible(&self, motion: &Motion, edge: Edge) -> bool {
        if self.overview { !motion.is_overview_hidden(edge) } else { motion.is_open(edge) }
    }

    fn reveal(&self, motion: &mut Motion, edge: Edge, show: bool) -> bool {
        if self.overview { motion.set_overview_hidden(edge, !show) }
        else { motion.set_open(edge, show) }
    }

    pub(super) fn preview(&self) -> Option<Edge> {
        self.revealed
    }

    // Manual size or visibility changes transfer ownership to the user.
    pub(super) fn take_over(&mut self, edge: Edge) {
        if self.revealed == Some(edge) {
            self.revealed = None;
        }
        self.candidate = None;
        self.suppressed = Some(edge);
    }

    pub(super) fn cancel(&mut self, motion: &mut Motion) {
        if let Some(edge) = self.revealed {
            if motion.fullscreen_target() != Some(edge)
                && motion.is_expanded(edge) == self.opened_expanded
            {
                self.reveal(motion, edge, false);
            }
        }
        *self = Self::default();
    }

    pub(super) fn update(
        &mut self,
        motion: &mut Motion,
        view: Viewport,
        options: Options,
        pointer: Option<[f64; 2]>,
        dt: f64,
        manual: [bool; 5],
        busy: bool,
    ) -> Result<(), String> {
        // The desktop cursor continues beyond the viewport. Its indicator stays
        // on the boundary. Keep signed distances so overshooting still counts
        // and a corner selects the edge with the larger overshoot. Never
        // clamp the editor pointer itself, which would redirect clicks.
        let margin = (view.ui_scale() * 10.).clamp(8., 20.);
        let near = pointer.and_then(|[x, y]| {
            let distance = [y, view.height - y, x, view.width - x];
            if distance.iter().any(|d| !d.is_finite()) {
                return None;
            }
            Edge::ALL
                .into_iter()
                .filter(|e| distance[*e as usize] <= margin)
                .min_by(|a, b| distance[*a as usize].total_cmp(&distance[*b as usize]))
                .map(|e| logical(e, options))
        });
        if manual.iter().any(|&v| v) {
            if self.revealed.is_some_and(|edge| {
                manual[4]
                    || Edge::ALL
                        .iter()
                        .any(|&e| manual[e as usize] && logical(e, options) == edge)
            }) {
                self.revealed = None;
            }
            self.suppressed = near.filter(|edge| manual[4] || Edge::ALL.into_iter()
                .any(|e| manual[e as usize] && logical(e, options) == *edge));
        }
        if self.suppressed != near {
            self.suppressed = None;
        }
        // Never steal a drag or change layout under an open menu.
        if busy || manual.iter().any(|&v| v) {
            self.candidate = None;
            self.away = 0.;
            return Ok(());
        }
        let elapsed = dt.clamp(0., 0.05);
        if let Some(edge) = self.revealed {
            if !self.visible(motion, edge)
                || motion.is_expanded(edge) != self.opened_expanded
                || motion.fullscreen_target() == Some(edge)
            {
                self.revealed = None;
            } else {
                let rect = panel_layout::layout(view, &motion.snapshot(), options)?[edge as usize];
                let inside = pointer.is_some_and(|[x, y]| {
                    x >= rect.x - margin
                        && x <= rect.x + rect.width + margin
                        && y >= rect.y - margin
                        && y <= rect.y + rect.height + margin
                });
                if inside || near == Some(edge) {
                    self.away = 0.;
                    return Ok(());
                }
                self.away += elapsed;
                if self.away < 0.20 {
                    return Ok(());
                }
                self.reveal(motion, edge, false);
                self.revealed = None;
            }
        }
        let target = near.filter(|&edge| !self.visible(motion, edge) && self.suppressed != Some(edge));
        if self.candidate != target {
            self.candidate = target;
            self.dwell = 0.;
        }
        if let Some(edge) = target {
            self.dwell += elapsed;
            if self.dwell >= 0.14 && self.reveal(motion, edge, true) {
                self.opened_expanded = motion.is_expanded(edge);
                self.revealed = Some(edge);
                self.candidate = None;
                self.away = 0.;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const VIEW: Viewport = Viewport {
        width: 1280.,
        height: 720.,
        canvas_scale: 1.,
    };
    const CENTER: [f64; 2] = [640., 360.];
    fn tick(h: &mut Hover, m: &mut Motion, o: Options, p: [f64; 2], busy: bool, frames: usize) {
        for _ in 0..frames {
            h.update(m, VIEW, o, Some(p), 0.025, [false; 5], busy)
                .unwrap();
            m.advance(0.025);
        }
    }

    #[test]
    fn overview_preview_preserves_native_panel_state() {
        let mut h = Hover::default();
        let mut m = Motion::default();
        m.set_animations_enabled(false);
        m.set_open(Edge::Left, true);
        m.set_overview_hidden(Edge::Left, true);
        h.set_mode(&mut m, true);
        let view = Viewport { canvas_scale: 0.5, ..VIEW };
        for (point, hidden) in [([0., 360.], false), (CENTER, true)] {
            for _ in 0..16 {
                h.update(&mut m, view, Options::default(), Some(point), 0.025, [false; 5], false).unwrap();
                m.advance(0.025);
            }
            assert_eq!(m.is_overview_hidden(Edge::Left), hidden);
            assert!(m.is_open(Edge::Left));
        }
    }

    #[test]
    fn edge_hover_retains_size_and_respects_manual_changes() {
        let mut h = Hover::default();
        let mut m = Motion::default();
        m.set_animations_enabled(false);
        m.set_expanded(Edge::Left, true);
        m.set_open(Edge::Left, false);
        let opts = Options::default();
        let p = [1., 360.];
        tick(&mut h, &mut m, opts, p, false, 10);
        assert!(m.is_open(Edge::Left) && m.is_expanded(Edge::Left));
        tick(&mut h, &mut m, opts, [1278., 360.], false, 10);
        assert!(!m.is_open(Edge::Left));
        tick(&mut h, &mut m, opts, p, false, 10);
        h.take_over(Edge::Left);
        tick(&mut h, &mut m, opts, CENTER, false, 15);
        assert!(m.is_open(Edge::Left));
        m.set_open(Edge::Left, false);
        h.take_over(Edge::Left);
        tick(&mut h, &mut m, opts, p, false, 20);
        assert!(!m.is_open(Edge::Left));
    }

    #[test]
    fn edge_hover_tracks_swaps_and_only_retracts_its_own_panel() {
        for swapped in [false, true] {
            let opts = Options {
                swap_sides: swapped,
                swap_horizontal: swapped,
                ..Default::default()
            };
            for (edge, p) in
                Edge::ALL
                    .into_iter()
                    .zip([[640., 1.], [640., 719.], [1., 360.], [1279., 360.]])
            {
                let mut h = Hover::default();
                let mut m = Motion::default();
                let target = logical(edge, opts);
                tick(&mut h, &mut m, opts, p, true, 12);
                tick(&mut h, &mut m, opts, p, false, 3);
                assert!(!m.is_open(target));
                tick(&mut h, &mut m, opts, p, false, 32);
                assert!(m.is_open(target));
                let inside = panel_layout::layout(VIEW, &m.snapshot(), opts).unwrap()
                    [target as usize]
                    .center();
                tick(&mut h, &mut m, opts, inside, false, 20);
                tick(&mut h, &mut m, opts, CENTER, true, 12);
                assert!(m.is_open(target));
                tick(&mut h, &mut m, opts, CENTER, false, 12);
                assert!(!m.is_open(target));
                m.set_open(target, true);
                tick(&mut h, &mut m, opts, p, false, 12);
                tick(&mut h, &mut m, opts, CENTER, false, 12);
                assert!(m.is_open(target));
            }
        }
    }
}

#[cfg(test)]mod tests {
 use super::*;
 #[test]fn monastery_ignition_consumption_and_ash(){let mut s=State::default();s.evolve(0.,true);s.evolve(1.9,true);assert!(s.lit.is_none());s.evolve(2.,true);assert_eq!(s.lit,Some(2.));assert!((s.remaining(902.)-0.5).abs()<1e-12);assert!((s.tip([0.;3],902.)[1]-0.07).abs()<1e-12);s.evolve(1802.,false);assert!(s.spent);assert!(s.lit.is_none());assert_eq!(s.remaining(1802.),0.);assert_eq!(s.smoke_end,Some(1807.));}
 #[test]fn monastery_aborted_ignition_and_absolute_time(){let mut s=State::default();s.evolve(0.,true);s.evolve(1.,false);s.evolve(5.,true);assert!(s.lit.is_none());s.evolve(7.,true);s.evolve(4000.,false);assert!(s.spent);assert_eq!(s.smoke_end,Some(1812.));}
 #[test]fn monastery_pick_requires_close_aim(){assert!(State::target([0.;3],[0.,0.,1.],[0.,0.,1.]));assert!(!State::target([0.;3],[0.,0.,1.],[0.,0.,3.]));assert!(!State::target([0.;3],[0.,0.,1.],[0.2,0.,1.]));}
}

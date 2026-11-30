#[cfg(test)]
mod tests {
    use super::*;
    fn visitor() -> Visitor {
        Visitor {
            name: "Test",
            routine: "lap",
            lines: ["a", "b", "c"],
            route: vec![[0., 0., 0.], [2., 0., 0.]],
            segment: 0,
            position: [0.; 3],
            speed: 1.,
            wait: 0.,
            dwell: 1.,
            entity: 1,
            event: Value::Null,
            line: 0,
        }
    }
    #[test]
    fn route_loops_and_waits_without_teleporting() {
        let mut v = visitor();
        for _ in 0..8 {
            advance(&mut v, 0.25);
        }
        assert_eq!(v.position, [2., 0., 0.]);
        assert_eq!(v.wait, 1.);
        advance(&mut v, 0.25);
        assert_eq!(v.position, [2., 0., 0.]);
        for _ in 0..11 {
            advance(&mut v, 0.25);
        }
        assert_eq!(v.position, [0.; 3]);
        assert_eq!(v.segment, 0);
    }
    #[test]
    fn repeated_routines_remain_bounded_and_independent() {
        let mut fast = visitor();
        fast.dwell = 0.;
        fast.speed = 1.5;
        let mut resting = visitor();
        resting.dwell = 4.;
        resting.speed = 0.85;
        let mut diverged = false;
        for _ in 0..12000 {
            for v in [&mut fast, &mut resting] {
                let previous = v.position;
                advance(v, 0.25);
                assert!(v.position.iter().all(|x| x.is_finite()));
                assert!((0. ..=2.).contains(&v.position[0]));
                assert!(length(sub(v.position, previous)) <= v.speed * 0.25 + 1e-10);
            }
            diverged |= length(sub(fast.position, resting.position)) > 0.5;
        }
        assert!(diverged);
    }

    #[test]
    fn zero_time_preserves_routine() {
        let mut v = visitor();
        advance(&mut v, 0.);
        assert_eq!(v.position, [0.; 3]);
        assert_eq!(v.segment, 0);
    }
}

//! Fixed sea views for the existing bounded, verified gameplay replay only.
//! No renderer substitute: normal world, water, weather and audio keep running.
use super::{V, cross, normalized};

fn parse(name: &str, height: Option<&str>) -> Result<(V, V), String> {
    let above_sea = height
        .unwrap_or("35")
        .parse::<f64>()
        .map_err(|_| "WORMWOOD_OCEAN_REVIEW_HEIGHT must be metres above sea level")?;
    if !above_sea.is_finite() || !(2.0..=2_000.0).contains(&above_sea) {
        return Err("WORMWOOD_OCEAN_REVIEW_HEIGHT must be in 2..2000 metres".into());
    }
    let (east, south, eastward, town_lake) = match name {
        "northern-sea-west" => (0., -8_000., false, false),
        "northern-sea-east" => (0., -8_000., true, false),
        "eastern-coast-west" => (crate::terrain::regions::COAST + 1_500., 0., false, false),
        "eastern-coast-east" => (crate::terrain::regions::COAST + 1_500., 0., true, false),
        // This fixture uses the drainage chart's actual x=0,z=-300 location,
        // rather than the authored town-relative east/south chart above.
        "town-lake-west" => (-crate::terrain::regions::TOWN_X, -300. - crate::terrain::regions::TOWN_Z, false, true),
        "town-lake-east" => (-crate::terrain::regions::TOWN_X, -300. - crate::terrain::regions::TOWN_Z, true, true),
        _ => return Err(
            "WORMWOOD_OCEAN_REVIEW_VIEW must be northern-sea-west/east, eastern-coast-west/east or town-lake-west/east"
                .into(),
        ),
    };
    let up = normalized([
        east + crate::terrain::regions::TOWN_X,
        crate::terrain::RADIUS,
        south + crate::terrain::regions::TOWN_Z,
    ]);
    // The authored sea mean is -3.5 m; the inland fixture follows the actual
    // drainage lake level rather than mislabelling that lake as ocean water.
    let surface = if town_lake {
        crate::terrain::drainage::water(up)
            .ok_or("town-lake review point has no physical drainage water")?
            .level
    } else {
        -3.5
    };
    let eye = up.map(|n| n * (crate::terrain::RADIUS + surface + above_sea));
    let east = normalized(cross([0., 0., -1.], up));
    let direction = if eastward { 1. } else { -1. };
    let pitch = -2f64.to_radians();
    let forward = normalized(std::array::from_fn(|i| {
        east[i] * direction * pitch.cos() + up[i] * pitch.sin()
    }));
    Ok((eye, forward))
}

/// Called exclusively inside PlanetNavigationSystem's opt-in verified replay
/// guard. Cache the environment once; ordinary gameplay cannot select a pose.
pub(super) fn view() -> Result<Option<(V, V)>, String> {
    static POSE: std::sync::OnceLock<Result<Option<(V, V)>, String>> = std::sync::OnceLock::new();
    POSE.get_or_init(|| {
        let Ok(name) = std::env::var("WORMWOOD_OCEAN_REVIEW_VIEW") else {
            return Ok(None);
        };
        let height = std::env::var("WORMWOOD_OCEAN_REVIEW_HEIGHT").ok();
        parse(&name, height.as_deref()).map(Some)
    })
    .clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sea_review_poses_have_requested_height_and_opposite_headings() {
        for site in ["northern-sea", "eastern-coast"] {
            let (eye, west) = parse(&format!("{site}-west"), Some("35")).unwrap();
            let (other, east) = parse(&format!("{site}-east"), Some("35")).unwrap();
            assert_eq!(eye, other);
            let radius = eye.iter().map(|v| v * v).sum::<f64>().sqrt();
            assert!((radius - crate::terrain::RADIUS - 31.5).abs() < 1e-7);
            assert!(west[0] < -0.99 && east[0] > 0.99);
            for direction in [west, east] {
                assert!((direction.iter().map(|v| v * v).sum::<f64>() - 1.).abs() < 1e-12);
                assert!(direction.iter().all(|v| v.is_finite()));
            }
        }
    }
    #[test]
    fn sea_review_rejects_unknown_views_and_unbounded_heights() {
        assert!(parse("unknown", None).is_err());
        for height in ["NaN", "inf", "1", "2001", "bad"] {
            assert!(parse("northern-sea-west", Some(height)).is_err());
        }
    }
}

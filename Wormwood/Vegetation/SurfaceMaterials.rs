//! Authored image surfaces for near foliage and the Blender understory meshes.
//! The immutable atlas is appended to the already-bound tree image storage once
//! during renderer setup; no image synthesis or upload occurs during frames.
pub const TILE_SIZE: usize = 256;
pub const COLUMNS: usize = 12;
pub const TILE_CAPACITY: usize = 24;
pub const ATLAS_HEIGHT: usize = TILE_SIZE * (TILE_CAPACITY / COLUMNS);
pub const BYTES: &[u8] = include_bytes!("../Procedures/Assets/Vegetation/surfaces.rgba");
/// The original image and surface prefixes retain their existing byte offsets.
pub const BASE_HEIGHT: usize = super::impostor::ATLAS_HEIGHT + ATLAS_HEIGHT;
pub const MIP_LEVELS: usize = 9;
pub const MIP_TILE_WIDTH: [usize; MIP_LEVELS] = [192, 96, 48, 24, 12, 6, 3, 1, 1];
pub const MIP_TILE_HEIGHT: [usize; MIP_LEVELS] = [256, 128, 64, 32, 16, 8, 4, 2, 1];
/// Offsets are RGBA pixels, not bytes. Level zero is the original tree atlas.
pub const MIP_OFFSETS: [usize; MIP_LEVELS] = [
    0, 12582912, 15335424, 16023552, 16195584, 16238592, 16249344, 16252032, 16252480,
];
pub const MIP_END: usize = 16252704;
pub const COVER_BINS: usize = 17;
pub const LEAF_CUTOFF_OFFSET: usize = 16253952;
pub const WOOD_CUTOFF_OFFSET: usize = LEAF_CUTOFF_OFFSET + MIP_LEVELS * 112 * COVER_BINS;
pub const CUTOFF_END: usize = WOOD_CUTOFF_OFFSET + MIP_LEVELS * 112;
/// One rectangular payload is shared by the OpenGL texture and native storage buffers.
pub const COMBINED_HEIGHT: usize = 5297;
pub const UPLOAD_BYTES: usize = super::impostor::ATLAS_WIDTH * COMBINED_HEIGHT * 4;

/// Box-filter each species/view/layer independently. RGB is already coverage
/// premultiplied in the base atlas, so averaging RGBA preserves masked normals.
fn downsample_tiles(
    source: &[u8],
    tile_width: usize,
    tile_height: usize,
    columns: usize,
    rows: usize,
) -> Vec<u8> {
    let width = (tile_width / 2).max(1);
    let height = (tile_height / 2).max(1);
    let source_width = tile_width * columns;
    let destination_width = width * columns;
    assert_eq!(source.len(), source_width * tile_height * rows * 4);
    let mut result = vec![0; destination_width * height * rows * 4];
    for row in 0..rows {
        for column in 0..columns {
            for y in 0..height {
                for x in 0..width {
                    // The 3->1 final width includes all three columns, not just the first two.
                    let x0 = x * tile_width / width;
                    let x1 = (x + 1) * tile_width / width;
                    let y0 = y * tile_height / height;
                    let y1 = (y + 1) * tile_height / height;
                    let count = ((x1 - x0) * (y1 - y0)) as u32;
                    let mut sum = [0u32; 4];
                    for sy in y0..y1 {
                        for sx in x0..x1 {
                            let offset = ((row * tile_height + sy) * source_width
                                + column * tile_width
                                + sx)
                                * 4;
                            for c in 0..4 {
                                sum[c] += source[offset + c] as u32;
                            }
                        }
                    }
                    let offset = ((row * height + y) * destination_width + column * width + x) * 4;
                    for c in 0..4 {
                        result[offset + c] = ((sum[c] + count / 2) / count) as u8;
                    }
                }
            }
        }
    }
    result
}

fn alpha_histogram(bytes: &[u8], level: usize, view: usize, layer: usize) -> [usize; 256] {
    let width = MIP_TILE_WIDTH[level];
    let height = MIP_TILE_HEIGHT[level];
    let stride = width * 16;
    let start =
        MIP_OFFSETS[level] + (layer * 7 + view / 16) * height * stride + (view % 16) * width;
    let mut histogram = [0; 256];
    for y in 0..height {
        for x in 0..width {
            histogram[bytes[(start + y * stride + x) * 4 + 3] as usize] += 1;
        }
    }
    histogram
}

/// Select a cutoff with the closest attainable coverage. Prefer the original
/// 0.35 cutoff when several values represent the same quantized area.
fn coverage_cutoff(histogram: &[usize; 256], target: f64) -> u8 {
    if target <= 0. {
        return 255;
    }
    let mut above: usize = histogram.iter().sum();
    let mut best = 89usize;
    let mut error = f64::INFINITY;
    for cutoff in 0..256 {
        above -= histogram[cutoff];
        let current = (above as f64 - target).abs();
        if current < error || (current == error && cutoff.abs_diff(89) < best.abs_diff(89)) {
            best = cutoff;
            error = current;
        }
    }
    best as u8
}

fn append_mips_and_cutoffs(bytes: &mut Vec<u8>) {
    assert_eq!(bytes.len(), super::impostor::ATLAS_WIDTH * BASE_HEIGHT * 4);
    for level in 1..MIP_LEVELS {
        assert_eq!(bytes.len() / 4, MIP_OFFSETS[level]);
        let previous = MIP_OFFSETS[level - 1] * 4;
        let size = MIP_TILE_WIDTH[level - 1] * 16 * MIP_TILE_HEIGHT[level - 1] * 14 * 4;
        let level_bytes = downsample_tiles(
            &bytes[previous..previous + size],
            MIP_TILE_WIDTH[level - 1],
            MIP_TILE_HEIGHT[level - 1],
            16,
            14,
        );
        bytes.extend(level_bytes);
    }
    assert_eq!(bytes.len() / 4, MIP_END);
    bytes.resize(LEAF_CUTOFF_OFFSET * 4, 0);
    let base_coverage: Vec<_> = (0..2)
        .flat_map(|layer| (0..112).map(move |view| (layer, view)))
        .map(|(layer, view)| {
            alpha_histogram(bytes, 0, view, layer)[90..]
                .iter()
                .sum::<usize>() as f64
                / (192. * 256.)
        })
        .collect();
    // Leaf cutoffs: [mip][species/view][17 evenly spaced seasonal covers].
    for level in 0..MIP_LEVELS {
        for view in 0..112 {
            let histogram = alpha_histogram(bytes, level, view, 1);
            let area = (MIP_TILE_WIDTH[level] * MIP_TILE_HEIGHT[level]) as f64;
            for cover in 0..COVER_BINS {
                let target =
                    base_coverage[112 + view] * area * cover as f64 / (COVER_BINS - 1) as f64;
                let cutoff = coverage_cutoff(&histogram, target);
                bytes.extend([cutoff, cutoff, cutoff, 255]);
            }
        }
    }
    assert_eq!(bytes.len() / 4, WOOD_CUTOFF_OFFSET);
    // Wood does not shed, but its thin branches need coverage-preserving mips.
    for level in 0..MIP_LEVELS {
        for view in 0..112 {
            let histogram = alpha_histogram(bytes, level, view, 0);
            let area = (MIP_TILE_WIDTH[level] * MIP_TILE_HEIGHT[level]) as f64;
            let cutoff = coverage_cutoff(&histogram, base_coverage[view] * area);
            bytes.extend([cutoff, cutoff, cutoff, 255]);
        }
    }
    assert_eq!(bytes.len() / 4, CUTOFF_END);
    bytes.resize(UPLOAD_BYTES, 0);
}
pub fn tree_upload_bytes() -> &'static [u8] {
    static DATA: std::sync::OnceLock<Box<[u8]>> = std::sync::OnceLock::new();
    DATA.get_or_init(|| {
        assert_eq!(BYTES.len(), super::impostor::ATLAS_WIDTH * ATLAS_HEIGHT * 4);
        let mut bytes = Vec::with_capacity(UPLOAD_BYTES);
        bytes.extend_from_slice(&super::impostor::BYTES[8..]);
        bytes.extend_from_slice(BYTES);
        append_mips_and_cutoffs(&mut bytes);
        bytes.into_boxed_slice()
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn image_atlas_preserves_impostor_prefix_and_varied_surface_pixels() {
        let bytes = tree_upload_bytes();
        assert_eq!(
            &bytes[..super::super::impostor::BYTES.len() - 8],
            &super::super::impostor::BYTES[8..]
        );
        let surface_start =
            super::super::impostor::ATLAS_WIDTH * super::super::impostor::ATLAS_HEIGHT * 4;
        assert_eq!(&bytes[surface_start..surface_start + BYTES.len()], BYTES);
        assert_eq!(
            bytes.len(),
            super::super::impostor::ATLAS_WIDTH * COMBINED_HEIGHT * 4
        );
        let manifest: serde_json::Value = serde_json::from_str(include_str!(
            "../Procedures/Assets/Vegetation/surfaces.json"
        ))
        .unwrap();
        assert_eq!(manifest["geometry_preserved"], true);
        assert_eq!(manifest["understory_assets"], 27);
        for tile in manifest["tiles"].as_array().unwrap() {
            let id = tile["index"].as_u64().unwrap() as usize;
            assert!(id < TILE_CAPACITY);
            let start = ((id / COLUMNS) * TILE_SIZE * super::super::impostor::ATLAS_WIDTH
                + (id % COLUMNS) * TILE_SIZE)
                * 4;
            let first = &BYTES[start..start + 3];
            assert!(
                (0..TILE_SIZE).any(|y| (0..TILE_SIZE).any(|x| {
                    let p = start + (y * super::super::impostor::ATLAS_WIDTH + x) * 4;
                    &BYTES[p..p + 3] != first
                })),
                "surface tile {id} is only a solid color"
            );
        }
    }
    #[test]
    fn mip_filter_never_reads_the_neighbouring_view_or_species_tile() {
        // Four distinct tiles share boundaries in both dimensions.
        let colors = [
            [255, 128, 128, 255],
            [128, 255, 128, 255],
            [128, 128, 255, 255],
            [0, 0, 0, 0],
        ];
        let mut source = vec![0; 4 * 4 * 4];
        for y in 0..4 {
            for x in 0..4 {
                source[(y * 4 + x) * 4..(y * 4 + x + 1) * 4]
                    .copy_from_slice(&colors[(y / 2) * 2 + x / 2]);
            }
        }
        assert_eq!(downsample_tiles(&source, 2, 2, 2, 2), colors.concat());
    }
    #[test]
    fn masked_normal_mips_remain_coverage_premultiplied() {
        let source = [
            [255, 128, 128, 255],
            [0, 0, 0, 0],
            [255, 128, 128, 255],
            [0, 0, 0, 0],
        ]
        .concat();
        let filtered = downsample_tiles(&source, 2, 2, 1, 1);
        assert_eq!(filtered, [128, 64, 64, 128]);
        let normal = [
            filtered[0] as f64 / filtered[3] as f64,
            filtered[1] as f64 / filtered[3] as f64,
            filtered[2] as f64 / filtered[3] as f64,
        ];
        assert_eq!(normal, [1., 0.5, 0.5]);
        // The odd 3 -> 1 step must include the final column.
        let source = [[0, 0, 0, 0], [0, 0, 0, 0], [255, 255, 255, 255]].concat();
        assert_eq!(downsample_tiles(&source, 3, 1, 1, 1), [85, 85, 85, 85]);
    }
    #[test]
    fn coverage_calibration_preserves_area_and_season_order() {
        let mut histogram = [0usize; 256];
        for i in 0..256 {
            histogram[i] = 1;
        }
        let mut previous = 255;
        for cover in 0..17 {
            let target = 200. * cover as f64 / 16.;
            let cutoff = coverage_cutoff(&histogram, target);
            assert!(cutoff <= previous);
            previous = cutoff;
            let actual: usize = histogram[cutoff as usize + 1..].iter().sum();
            assert!((actual as f64 - target).abs() <= 0.5);
        }
    }
    #[test]
    fn native_payload_layout_has_every_isolated_mip_and_cutoff() {
        let bytes = tree_upload_bytes();
        assert_eq!(bytes.len(), UPLOAD_BYTES);
        assert_eq!(
            bytes.len(),
            super::super::impostor::ATLAS_WIDTH * COMBINED_HEIGHT * 4
        );
        assert!(bytes.len() < 64 * 1024 * 1024);
        for level in 1..MIP_LEVELS {
            let end = MIP_OFFSETS[level] + MIP_TILE_WIDTH[level] * 16 * MIP_TILE_HEIGHT[level] * 14;
            assert_eq!(
                end,
                if level + 1 < MIP_LEVELS {
                    MIP_OFFSETS[level + 1]
                } else {
                    MIP_END
                }
            );
            let pixels = &bytes[MIP_OFFSETS[level] * 4..end * 4];
            assert!(
                pixels
                    .chunks_exact(4)
                    .all(|p| p[..3].iter().all(|c| *c <= p[3]))
            );
        }
        assert!(MIP_END <= LEAF_CUTOFF_OFFSET);
        assert_eq!(
            WOOD_CUTOFF_OFFSET,
            LEAF_CUTOFF_OFFSET + MIP_LEVELS * 112 * COVER_BINS
        );
        assert!(CUTOFF_END <= bytes.len() / 4);
        for view in 0..112 {
            assert_eq!(bytes[(LEAF_CUTOFF_OFFSET + view * COVER_BINS + 16) * 4], 89);
            assert_eq!(bytes[(WOOD_CUTOFF_OFFSET + view) * 4], 89);
        }
        assert!(
            bytes[LEAF_CUTOFF_OFFSET * 4..CUTOFF_END * 4]
                .chunks_exact(4)
                .all(|p| p[0] == p[1] && p[1] == p[2] && p[3] == 255)
        );
        assert!(bytes[CUTOFF_END * 4..].iter().all(|b| *b == 0));
    }
}

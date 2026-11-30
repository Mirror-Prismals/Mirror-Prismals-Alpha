//! DYN: scale two RGB colors into extended hex, expand to four colors, and
//! normalize the quartet together before choosing a stereo output pair.

fn extended_digits(byte: u8) -> [u8; 2] {
    // Nearest integer to byte * 425 / 255 = byte * 5 / 3.
    let value = (u16::from(byte) * 5 + 1) / 3;
    // Both digit positions allow 0..P. Values 416..425 use PG..PP,
    // rather than introducing Q in the first position.
    let high = (value / 16).min(25);
    [high as u8, (value - high * 16) as u8]
}

/// Scale six input channels to 0..425, express them as twelve extended-hex
/// digits, then expand four triples by doubling each digit. All four colors
/// share one normalization scale, with their largest component mapped to 255.
/// An entirely black input stays black. No wrapping or per-color scaling.
pub fn transform(input: [u8; 6]) -> [[u8; 3]; 4] {
    let mut digits = [0_u8; 12];
    for (index, value) in input.into_iter().enumerate() {
        let pair = extended_digits(value);
        digits[index * 2] = pair[0];
        digits[index * 2 + 1] = pair[1];
    }
    let maximum = u16::from(digits.iter().copied().max().unwrap_or(0));
    if maximum == 0 {
        return [[0; 3]; 4];
    }
    // Doubling a digit gives 17 * digit. The common factor 17 cancels
    // against the quartet maximum, leaving digit * 255 / max_digit.
    std::array::from_fn(|color| {
        std::array::from_fn(|channel| {
            let value = u16::from(digits[color * 3 + channel]);
            ((value * 255 + maximum / 2) / maximum) as u8
        })
    })
}

/// Select the two output heads. Modes 1/2 take alternating colors, mode 3
/// alternates those pairs, and modes 4..7 use the requested fixed pairs.
/// `second` only affects mode 3. The caller handles mode 0 (DYN off).
pub fn pair(colors: [[u8; 3]; 4], mode: u8, second: bool) -> [u8; 6] {
    let (left, right) = match mode {
        2 => (1, 3),
        3 if second => (1, 3),
        4 => (0, 1),
        5 => (2, 3),
        6 => (0, 3),
        7 => (1, 2),
        _ => (0, 2),
    };
    [
        colors[left][0], colors[left][1], colors[left][2],
        colors[right][0], colors[right][1], colors[right][2],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supplied_example_scales_all_four_colors_together() {
        assert_eq!(transform([0x12, 0x34, 0x56, 0x78, 0x90, 0xab]), [
            [0x0f, 0xd2, 0x4b],
            [0x69, 0x78, 0xe1],
            [0xb4, 0x78, 0xe1],
            [0x00, 0xff, 0xc3],
        ]);
    }

    #[test]
    fn upper_endpoint_uses_pp_and_black_does_not_divide_by_zero() {
        assert_eq!(extended_digits(255), [25, 25]);
        assert_eq!(extended_digits(250), [25, 17]);
        assert_eq!(transform([0; 6]), [[0; 3]; 4]);
        assert_eq!(transform([255; 6]), [[255; 3]; 4]);
        for value in 1..=255_u8 {
            let colors = transform([value; 6]);
            assert_eq!(colors.into_iter().flatten().max(), Some(255));
        }
    }

    #[test]
    fn all_seven_modes_choose_the_requested_colors() {
        let colors = [[1, 2, 3], [4, 5, 6], [7, 8, 9], [10, 11, 12]];
        let expected = [
            [1, 2, 3, 7, 8, 9],
            [4, 5, 6, 10, 11, 12],
            [1, 2, 3, 7, 8, 9],
            [1, 2, 3, 4, 5, 6],
            [7, 8, 9, 10, 11, 12],
            [1, 2, 3, 10, 11, 12],
            [4, 5, 6, 7, 8, 9],
        ];
        for mode in 1..=7 {
            assert_eq!(pair(colors, mode, false), expected[usize::from(mode - 1)]);
        }
        assert_eq!(pair(colors, 3, true), expected[1]);
    }
}

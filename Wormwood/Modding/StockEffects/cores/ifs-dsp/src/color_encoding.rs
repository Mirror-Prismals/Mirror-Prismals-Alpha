//! Color-to-control and color-to-audio mappings shared by both synthesis engines.

/// RGB preserves the original processor; Icosik folds each byte's hexadecimal
/// digits using `10 * high + low`, keeping the resulting 0..=165 values in
/// the ordinary 0..=255 RGB range without expanding them to full intensity.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ColorEncoding {
    #[default]
    Rgb,
    Icosik,
}

/// The literal Icosik digit mapping. It intentionally has collisions and drops
/// by five at each hexadecimal low-digit rollover.
pub const fn ico_channel(byte: u8) -> u8 {
    10 * (byte / 16) + byte % 16
}

fn readout_byte(value: f64) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8
}

impl ColorEncoding {
    fn output_bytes(self, colors: &[f64; 6], start: usize) -> [u8; 3] {
        std::array::from_fn(|i| {
            let value = readout_byte(colors[start + i]);
            match self { Self::Rgb => value, Self::Icosik => ico_channel(value) }
        })
    }

    /// The post-synthesis Subhex transform is deliberately separate from the
    /// readout_colors method that feeds the recurrence.
    pub fn output_colors(self, colors: [f64; 6], subhex: bool) -> [f64; 6] {
        if !subhex { return self.readout_colors(colors); }
        let a = crate::subhex::rgb(self.output_bytes(&colors, 0));
        let b = crate::subhex::rgb(self.output_bytes(&colors, 3));
        [a[0], a[1], a[2], b[0], b[1], b[2]].map(|v| f64::from(v) / 255.0)
    }

    /// Feed a later color transform from the same Subhex transition as audio.
    pub fn fading_output_colors(self, colors: [f64; 6], mix: f64) -> [f64; 6] {
        if mix == 0.0 { return self.readout_colors(colors); }
        let transformed = self.output_colors(colors, true);
        if mix == 1.0 { return transformed; }
        let original = self.readout_colors(colors);
        std::array::from_fn(|i| original[i] * (1.0 - mix) + transformed[i] * mix)
    }

    /// Smooth the output-mode switch before the existing DC blocker and gain.
    pub fn output_sample(self, colors: &[f64; 6], start: usize, mix: f64) -> f64 {
        let original = self.color_sample(colors, start);
        if mix == 0.0 { return original; }
        let [r, g, b] = crate::subhex::rgb(self.output_bytes(colors, start));
        let code = (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b);
        let transformed = (f64::from(code) - 8_388_608.0) / 8_388_608.0;
        if mix == 1.0 { transformed } else { original * (1.0 - mix) + transformed * mix }
    }

    pub fn input_channel(self, byte: u8) -> f64 {
        match self {
            Self::Rgb => f64::from(byte) / 255.0,
            Self::Icosik => f64::from(ico_channel(byte)) / 255.0,
        }
    }

    /// Transform a raw, normalized circuit readout exactly once. RGB returns
    /// the continuous original value, avoiding extra feedback quantization.
    pub fn readout_channel(self, value: f64) -> f64 {
        match self {
            Self::Rgb => value,
            Self::Icosik => self.input_channel(readout_byte(value)),
        }
    }

    pub fn readout_colors(self, colors: [f64; 6]) -> [f64; 6] {
        colors.map(|value| self.readout_channel(value))
    }

    /// Pack one head's raw readout as audio. Icosik keeps its 0..=165 digits
    /// in the existing RGB byte positions and retains the existing PCM scale.
    /// Its reduced range is intentional; it is not expanded to reach +1.
    pub fn color_sample(self, colors: &[f64; 6], start: usize) -> f64 {
        match self {
            Self::Rgb => {
                // Keep the original floating-point operation order exactly.
                let r = (colors[start].clamp(0.0, 1.0) * 255.0 + 0.5).floor();
                let g = (colors[start + 1].clamp(0.0, 1.0) * 255.0 + 0.5).floor();
                let b = (colors[start + 2].clamp(0.0, 1.0) * 255.0 + 0.5).floor();
                ((r * 65536.0 + g * 256.0 + b) - 8_388_608.0) / 8_388_608.0
            }
            Self::Icosik => {
                let r = f64::from(ico_channel(readout_byte(colors[start])));
                let g = f64::from(ico_channel(readout_byte(colors[start + 1])));
                let b = f64::from(ico_channel(readout_byte(colors[start + 2])));
                ((r * 65536.0 + g * 256.0 + b) - 8_388_608.0) / 8_388_608.0
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_mapping_covers_all_166_values_and_preserves_collisions() {
        let mut counts = [0_u16; 166];
        for byte in 0..=255_u8 {
            counts[usize::from(ico_channel(byte))] += 1;
        }
        assert!(counts.iter().all(|&count| count == 1 || count == 2));
        assert_eq!(counts.iter().filter(|&&count| count == 2).count(), 90);
        assert_eq!(ico_channel(0x0f), 15);
        assert_eq!(ico_channel(0x10), 10);
        assert_eq!(ico_channel(0xa0), 100);
        assert_eq!(ico_channel(0xde), 144);
        assert_eq!(ico_channel(0xe4), 144);
        assert_eq!(ico_channel(0xff), 165);
    }

    #[test]
    fn ico_audio_keeps_literal_digits_in_rgb_byte_positions_without_expansion() {
        let encoding = ColorEncoding::Icosik;
        assert_eq!(encoding.color_sample(&[0.0; 6], 0), -1.0);
        let maximum = (165.0 * 65536.0 + 165.0 * 256.0 + 165.0 - 8_388_608.0)
            / 8_388_608.0;
        assert_eq!(encoding.color_sample(&[1.0; 6], 3), maximum);
        assert!(maximum < 0.3);
        let colors = [0xe4 as f64 / 255.0, 0xdf as f64 / 255.0, 0x9f as f64 / 255.0,
                      0.0, 0.0, 0.0];
        let expected = (144.0 * 65536.0 + 145.0 * 256.0 + 105.0 - 8_388_608.0)
            / 8_388_608.0;
        assert_eq!(encoding.color_sample(&colors, 0), expected);
        for byte in 0..=255_u8 {
            let x = f64::from(byte) / 255.0;
            assert_eq!(encoding.readout_channel(x), f64::from(ico_channel(byte)) / 255.0);
            assert!(encoding.readout_channel(x) <= 165.0 / 255.0);
            assert_eq!((encoding.readout_channel(x) * 255.0).round() as u8, ico_channel(byte));
        }
    }

    #[test]
    fn ico_control_and_feedback_values_keep_the_reduced_rgb_range() {
        let encoding = ColorEncoding::Icosik;
        assert_eq!(encoding.input_channel(0xff), 165.0 / 255.0);
        assert_eq!(encoding.input_channel(0xa0), 100.0 / 255.0);
        assert_eq!(encoding.readout_channel(1.0), 165.0 / 255.0);
        assert_eq!(encoding.readout_channel(0.0), 0.0);
        assert!(encoding.input_channel(0x0f) > encoding.input_channel(0x10));
    }

    #[test]
    fn rgb_feedback_is_not_quantized() {
        let values = [0.000123, 0.123456, 0.345678, 0.456789, 0.987654, 1.0];
        assert_eq!(ColorEncoding::Rgb.readout_colors(values), values);
        assert_eq!(ColorEncoding::Rgb.input_channel(128), 128.0 / 255.0);
    }
}

//! Subhex output-color experiment. Uses the supplied explicit minus rules and
//! the original converter's expansion, six-channel shift, and modulo-256 wrap.

// Nearest allowed digit from the supplied 0/8/F alphabet; ties prefer zero.
fn digit(value: u8) -> u8 {
    match value {
        0..=4 => 0,
        5..=11 => 8,
        _ => 15,
    }
}

/// Expand six digits into R/O/G/C/B/P, using the latest Subhex minus rules.
/// `minus` is the position before a digit (0..5); trailing minus is invalid.
pub fn expand(digits: [u8; 6], minus: usize) -> [u8; 6] {
    assert!(minus < 6);
    let d = digits.map(i16::from);
    let mut channels = std::array::from_fn::<_, 6, _>(|i| 16 * d[i] + d[(i + 1) % 6]);
    if minus == 0 {
        // This deliberately differs from the generalized OCPNORM parser.
        channels[0] = -channels[0];
        channels[2] = 16 * d[2] - d[3];
        channels[3] = -channels[3];
    } else {
        channels[minus - 1] = 16 * d[minus - 1] - d[minus];
        channels[minus] = -channels[minus];
    }
    let offset = channels.iter().copied().min().unwrap_or(0).min(0);
    channels.map(|value| (value - offset).rem_euclid(256) as u8)
}

/// Adapt an output RGB byte triplet to the script's alphabet and use a leading
/// minus (`%~-XXXXXX`). O/C/P participate in the shift; R/G/B are the new color.
pub fn rgb(bytes: [u8; 3]) -> [u8; 3] {
    let digits = [
        digit(bytes[0] >> 4), digit(bytes[0] & 15),
        digit(bytes[1] >> 4), digit(bytes[1] & 15),
        digit(bytes[2] >> 4), digit(bytes[2] & 15),
    ];
    let channels = expand(digits, 0);
    [channels[0], channels[2], channels[4]]
}

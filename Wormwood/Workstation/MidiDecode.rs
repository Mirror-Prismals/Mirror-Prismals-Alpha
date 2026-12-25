// CoreMIDI delivers complete channel messages, sometimes several per packet.
pub(super) fn decode(bytes: &[u8], mut emit: impl FnMut([u8; 3])) {
    let (mut status, mut first) = (0, None);
    for &b in bytes {
        match b {
            0xf8..=255 => continue,
            0x80..=0xf7 => {
                status = b;
                first = None;
            }
            _ if matches!(status >> 4, 8 | 9 | 11 | 14) => {
                if let Some(key) = first.take() {
                    emit([status, key, b]);
                } else {
                    first = Some(b);
                }
            }
            _ => {}
        }
    }
}

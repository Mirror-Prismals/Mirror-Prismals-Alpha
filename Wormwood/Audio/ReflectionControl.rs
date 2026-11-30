//! Additive wet control; the legacy dry renderer is never reconfigured here.
use std::sync::atomic::{AtomicU32, Ordering};
static WET: AtomicU32 = AtomicU32::new(1f32.to_bits());
pub(crate) fn wet_gain() -> f32 { f32::from_bits(WET.load(Ordering::Relaxed)) }
pub(crate) fn set_gain(gain: f32) -> Result<(), String> {
    if !gain.is_finite() || !(0. ..=1.).contains(&gain) { return Err("reflection wet gain must be within 0..1".into()); }
    WET.store(gain.to_bits(), Ordering::Relaxed);
    Ok(())
}
/// Called on the control thread, never from native audio.
pub(crate) fn refresh() {
    #[cfg(target_os="macos")]
    {
        unsafe extern "C" { fn ww_audio_reflection_gain() -> f32; }
        let _ = set_gain(unsafe { ww_audio_reflection_gain() });
    }
}
pub(crate) fn init() {
    refresh();
    if let Ok(value) = std::env::var("WORMWOOD_AUDIO_REFLECTIONS") {
        if let Ok(value) = value.parse::<f32>() { let _ = set_gain(value); }
    }
}

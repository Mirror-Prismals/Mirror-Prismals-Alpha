//! Product requirements, not a claim that every platform adapter is finished.
//! Web is a desktop DAW target. Keep OS services separate from presentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target { MacOS, Windows, Linux, Web, Ios, Android }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Presentation { Desktop, Touch }

impl Target {
    pub(crate) const fn presentation(self) -> Presentation {
        match self { Self::Ios | Self::Android => Presentation::Touch, _ => Presentation::Desktop }
    }
    pub(crate) const fn has_game_world(self) -> bool { !matches!(self, Self::Web) }
    pub(crate) const fn command_uses_super(self) -> bool { matches!(self, Self::MacOS) }
    pub(crate) const fn workstation_pointer_mode(self) -> Option<bool> {
        match self.presentation() { Presentation::Desktop => Some(true), Presentation::Touch => None }
    }
    pub(crate) const fn initial_workstation_size(self) -> [i32; 2] { [960, 600] }
}

// Unknown targets must be deliberately assigned instead of silently inheriting
// a crippled fallback. Browser compilation currently uses wasm32-wasip1.
pub(crate) const CURRENT: Target = if cfg!(target_arch = "wasm32") { Target::Web }
    else if cfg!(target_os = "macos") { Target::MacOS }
    else if cfg!(target_os = "windows") { Target::Windows }
    else if cfg!(target_os = "linux") { Target::Linux }
    else if cfg!(target_os = "ios") { Target::Ios }
    else if cfg!(target_os = "android") { Target::Android }
    else { panic!("Mirror target needs an explicit platform profile") };

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn parity_web_belongs_to_desktop() {
        for target in [Target::MacOS, Target::Windows, Target::Linux, Target::Web] {
            assert_eq!(target.presentation(), Presentation::Desktop);
        }
        assert!(!Target::Web.has_game_world());
        for target in [Target::MacOS, Target::Windows, Target::Linux] { assert!(target.has_game_world()); }
    }
    #[test] fn parity_mobile_has_touch_presentation_without_forking_the_document() {
        for target in [Target::Ios, Target::Android] { assert_eq!(target.presentation(), Presentation::Touch); }
    }
}

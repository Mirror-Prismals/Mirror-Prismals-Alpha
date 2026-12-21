//! Product requirements, not a claim that every platform adapter is finished.
//! Web is a desktop DAW target. Keep OS services separate from presentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    MacOS,
    Windows,
    Linux,
    Web,
    Ios,
    Android,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Presentation {
    Desktop,
    Touch,
}

// Put only real adapter facts here. A page, menu, transport action or saved
// value is never a capability. Two hosts using the same service must execute
// the same workflow even when their native calls are completely different.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DeviceService {
    CoreAudio,
    PortAudio,
    System,
}

impl DeviceService {
    pub(crate) const fn port_audio(self) -> bool {
        matches!(self, Self::PortAudio)
    }
    pub(crate) const fn managed(self) -> bool {
        !matches!(self, Self::System)
    }
    pub(crate) const fn deferred_access(self) -> bool {
        matches!(self, Self::CoreAudio)
    }
    // Existing documents use None for "follow system". PortAudio must
    // never turn that legacy value into a microphone authorization.
    pub(crate) const fn default_input(self) -> bool {
        !matches!(self, Self::PortAudio)
    }

    pub(crate) fn validate(
        self,
        input: Option<&str>,
        output: Option<&str>,
        external: bool,
    ) -> Result<(), String> {
        if self != Self::PortAudio {
            return Ok(());
        }
        if external {
            return Err("Device selection belongs to the external JACK server".into());
        }
        if let Some(name) = input.filter(|s| !s.is_empty()) {
            if (name.starts_with("ASIO::") || output.is_some_and(|d| d.starts_with("ASIO::")))
                && output != Some(name)
            {
                return Err("Choose the same ASIO device for input and output".into());
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Residency {
    Disabled,
    Prewarm,
    OnDemand,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InsertService {
    Desktop,
    Mobile,
    Unavailable,
}

impl Target {
    pub(crate) const fn devices(self) -> DeviceService {
        match self {
            Self::MacOS => DeviceService::CoreAudio,
            Self::Windows => DeviceService::PortAudio,
            _ => DeviceService::System,
        }
    }
    pub(crate) const fn inserts(self) -> InsertService {
        match self {
            Self::MacOS | Self::Windows => InsertService::Desktop,
            Self::Ios => InsertService::Mobile,
            _ => InsertService::Unavailable,
        }
    }
    // These are ABI contracts, never a reason to change editing semantics.
    pub(crate) const fn vst2_dll_host(self) -> bool {
        matches!(self, Self::Windows)
    }
    pub(crate) const fn desktop_plugins(self) -> bool {
        matches!(self.inserts(), InsertService::Desktop)
    }
    pub(crate) const fn insert_controls(self) -> bool {
        !matches!(self.inserts(), InsertService::Unavailable)
    }
    pub(crate) const fn touch(self) -> bool {
        matches!(self.presentation(), Presentation::Touch)
    }
    pub(crate) const fn browser_host(self) -> bool {
        matches!(self, Self::Web)
    }
    pub(crate) const fn native_desktop(self) -> bool {
        !self.touch() && !self.browser_host()
    }
    // An available shell is separate from the intended product matrix.
    // Linux's game adapter remains pending. Keep its workstation available.
    pub(crate) const fn interactive_shell(self) -> bool {
        matches!(self, Self::MacOS | Self::Windows | Self::Ios | Self::Web)
    }
    // Atlas eligibility must agree in both baked fallback and impostor selection.
    pub(crate) const fn desktop_tree_atlas(self) -> bool {
        !self.touch()
    }
    pub(crate) const fn mobile_audio(self) -> bool {
        matches!(self, Self::Ios)
    }
    pub(crate) const fn audio_connection(self) -> &'static str {
        if self.mobile_audio() {
            "IOSAudioConnectionSystem"
        } else {
            "JackConnectionSystem"
        }
    }
    pub(crate) const fn native_stock_editor(self) -> bool {
        self.appkit()
    }
    pub(crate) const fn appkit(self) -> bool {
        matches!(self, Self::MacOS)
    }
    pub(crate) const fn command_mask(self) -> i32 {
        if self.command_uses_super() { 8 } else { 2 }
    }

    // Windows defers allocation to avoid competing with first-scene GPU
    // work. Only allocation time differs. Both hosts park the same entity
    // and preserve the same document, audio graph and saved world position.
    fn residency_for(self, backend: &str, reference: bool, request: Option<&str>) -> Residency {
        if !self.resident_workstation() || backend != "WebGPU" || reference || request == Some("0")
        {
            Residency::Disabled
        } else if self == Self::Windows && request != Some("1") {
            Residency::OnDemand
        } else {
            Residency::Prewarm
        }
    }
    pub(crate) fn residency(self, backend: &str) -> Residency {
        self.residency_for(
            backend,
            std::env::var("WORMWOOD_WORKSTATION_REFERENCE_OPTICS").as_deref() == Ok("1"),
            std::env::var("WORMWOOD_WORKSTATION_PREWARM")
                .ok()
                .as_deref(),
        )
    }
    // These desktop adapters support the bounded CPU scene, projection and
    // geometry workers. Window events and GPU submissions stay on their owner.
    pub(crate) const fn scene_workers(self) -> bool {
        matches!(self, Self::MacOS | Self::Windows)
    }
    pub(crate) const fn resident_workstation(self) -> bool {
        matches!(self, Self::MacOS | Self::Windows)
    }
    pub(crate) const fn presentation(self) -> Presentation {
        match self {
            Self::Ios | Self::Android => Presentation::Touch,
            _ => Presentation::Desktop,
        }
    }
    pub(crate) const fn has_game_world(self) -> bool {
        !matches!(self, Self::Web)
    }
    pub(crate) const fn command_uses_super(self) -> bool {
        matches!(self, Self::MacOS)
    }
    pub(crate) const fn workstation_pointer_mode(self) -> Option<bool> {
        match self.presentation() {
            Presentation::Desktop => Some(true),
            Presentation::Touch => None,
        }
    }
    pub(crate) const fn initial_workstation_size(self) -> [i32; 2] {
        [960, 600]
    }
}

// Unknown targets must be deliberately assigned instead of silently inheriting
// a crippled fallback. Browser compilation currently uses wasm32-wasip1.
pub(crate) const CURRENT: Target = if cfg!(target_arch = "wasm32") {
    Target::Web
} else if cfg!(target_os = "macos") {
    Target::MacOS
} else if cfg!(target_os = "windows") {
    Target::Windows
} else if cfg!(target_os = "linux") {
    Target::Linux
} else if cfg!(target_os = "ios") {
    Target::Ios
} else if cfg!(target_os = "android") {
    Target::Android
} else {
    panic!("Mirror target needs an explicit platform profile")
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workstation_lifetime_only_differs_in_allocation_time() {
        use Residency::*;
        for target in [Target::MacOS, Target::Windows] {
            assert_eq!(target.residency_for("WebGPU", false, Some("1")), Prewarm);
            assert_eq!(target.residency_for("WebGPU", false, Some("0")), Disabled);
            assert_eq!(target.residency_for("WebGPU", true, Some("1")), Disabled);
            assert_eq!(target.residency_for("Vulkan", false, None), Disabled);
            assert!(target.interactive_shell() && target.native_desktop());
            assert!(
                target.devices().managed() && target.desktop_plugins() && target.insert_controls()
            );
            assert_eq!(target.audio_connection(), "JackConnectionSystem");
        }
        assert_eq!(Target::MacOS.residency_for("WebGPU", false, None), Prewarm);
        assert_eq!(
            Target::Windows.residency_for("WebGPU", false, None),
            OnDemand
        );
    }
    #[test]
    fn device_contract_preserves_explicit_input_and_driver_ownership() {
        let win = Target::Windows.devices();
        let core = Target::MacOS.devices();
        let input = Some("ASIO::Interface");
        assert!(!win.default_input() && core.default_input());
        assert!(win.validate(input, input, false).is_ok());
        assert!(win.validate(input, None, false).is_err());
        assert!(win.validate(Some("other"), input, false).is_err());
        assert!(win.validate(Some(""), input, false).is_ok());
        assert!(win.validate(None, None, true).is_err());
        assert!(
            core.validate(Some("Mic"), Some("Headphones"), false)
                .is_ok()
        );
    }
    #[test]
    fn desktop_scene_workers_are_explicit() {
        assert!(Target::MacOS.scene_workers() && Target::Windows.scene_workers());
        for target in [Target::Web, Target::Linux, Target::Ios, Target::Android] {
            assert!(!target.scene_workers());
        }
    }
    #[test]
    fn parity_web_belongs_to_desktop() {
        for target in [Target::MacOS, Target::Windows, Target::Linux, Target::Web] {
            assert_eq!(target.presentation(), Presentation::Desktop);
        }
        assert!(!Target::Web.has_game_world());
        for target in [Target::MacOS, Target::Windows, Target::Linux] {
            assert!(target.has_game_world());
        }
    }
    #[test]
    fn parity_mobile_has_touch_presentation_without_forking_the_document() {
        for target in [Target::Ios, Target::Android] {
            assert_eq!(target.presentation(), Presentation::Touch);
        }
    }
}

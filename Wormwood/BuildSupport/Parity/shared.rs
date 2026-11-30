//! Dependency-free tests of production policy, runnable on each native host.
//! This does not simulate a browser, a window, or an audio device.
#![allow(dead_code)]
#[path="../../Platform/Profile.rs"] mod profile;
#[path="../../Platform/Pointer.rs"] mod pointer;
#[path="../../Workstation/Navigation.rs"] mod navigation;

#[test]
fn parity_desktop_navigation_obeys_the_same_workflow() {
    use navigation::{Navigation,Input,Action};
    for target in [profile::Target::MacOS,profile::Target::Windows,profile::Target::Linux,profile::Target::Web] {
        assert_eq!(target.presentation(),profile::Presentation::Desktop);
        let mut nav=Navigation::default();
        assert_eq!(nav.update(Input{escape:true,..Default::default()}),Action::TogglePause,"{target:?}");
        assert_eq!(nav.update(Input{escape:true,pause_open:true,..Default::default()}),Action::None);
        assert_eq!(nav.update(Input{pause_open:true,resume:true,..Default::default()}),Action::Resume);
        // Browser can never exit into a game; native embedded mode is explicit.
        if target.has_game_world() {
            assert_eq!(nav.update(Input{embedded:true,escape:true,..Default::default()}),Action::ReturnToGame);
        }
    }
}

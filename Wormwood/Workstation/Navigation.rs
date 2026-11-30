//! Top-level DAW navigation. Embedded Escape always returns world ownership;
//! editor capture cannot turn the computer into a trap. Comma owns pause.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Action { #[default] None, ReturnToGame, CloseWindow, TogglePause, Resume }
#[derive(Default)]
pub(crate) struct Input {
    pub embedded: bool,
    pub escape: bool,
    pub pause_pressed: bool,
    pub escape_consumed: bool,
    pub pause_open: bool,
    pub resume: bool,
    pub exit_computer: bool,
}
#[derive(Default)]
pub(crate) struct Navigation { escape_down: bool }
impl Navigation {
    pub(crate) fn update(&mut self, input: Input) -> Action {
        let escape_pressed = input.escape && !self.escape_down;
        self.escape_down = input.escape;
        if (input.embedded && escape_pressed) || (input.pause_open && input.exit_computer) {
            return if input.embedded { Action::ReturnToGame } else { Action::CloseWindow };
        }
        if input.pause_open && input.resume { return Action::Resume; }
        if input.pause_pressed || (!input.embedded && escape_pressed && !input.escape_consumed) {
            return Action::TogglePause;
        }
        Action::None
    }
}
#[cfg(test)] mod tests {
    use super::*;
    #[test] fn embedded_escape_exits_even_during_editor_capture() {
        for consumed in [false,true] {for paused in [false,true] {
            let mut n=Navigation::default();
            assert_eq!(n.update(Input{embedded:true,escape:true,escape_consumed:consumed,pause_open:paused,..Default::default()}),Action::ReturnToGame);
            assert_eq!(n.update(Input{embedded:true,escape:true,..Default::default()}),Action::None);
        }}
    }
    #[test] fn comma_opens_and_closes_pause_without_leaving_computer() {
        let mut n=Navigation::default();
        for paused in [false,true] {assert_eq!(n.update(Input{embedded:true,pause_pressed:true,pause_open:paused,..Default::default()}),Action::TogglePause);}
        assert_eq!(n.update(Input{embedded:true,pause_open:true,resume:true,..Default::default()}),Action::Resume);
    }
    #[test] fn exit_computer_uses_world_return_only_when_embedded() {
        for embedded in [false,true] {
            let mut n=Navigation::default();
            assert_eq!(n.update(Input{embedded,pause_open:true,exit_computer:true,..Default::default()}),if embedded{Action::ReturnToGame}else{Action::CloseWindow});
            assert_eq!(n.update(Input{embedded,exit_computer:true,..Default::default()}),Action::None);
        }
    }
    #[test] fn standalone_escape_keeps_editor_cancel_and_pause_behavior() {
        let mut n=Navigation::default();
        assert_eq!(n.update(Input{escape:true,escape_consumed:true,..Default::default()}),Action::None);
        n.update(Input::default());
        assert_eq!(n.update(Input{escape:true,..Default::default()}),Action::TogglePause);
    }
}

use crate::play::PlaySessionState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayChromeState {
    pub playing: bool,
    pub paused: bool,
    pub can_enter: bool,
    pub can_stop: bool,
    pub can_pause: bool,
    pub can_step: bool,
    pub label: &'static str,
}

pub fn play_should_step_state(state: PlaySessionState) -> bool {
    state == PlaySessionState::Playing
}

pub fn play_can_step_one_state(state: PlaySessionState) -> bool {
    state == PlaySessionState::Paused
}

pub fn viewport_should_consume_play_snapshot(state: PlaySessionState) -> bool {
    state.is_active()
}

pub fn play_session_state_label(state: PlaySessionState) -> &'static str {
    match state {
        PlaySessionState::Stopped => "Stopped",
        PlaySessionState::Starting => "Starting",
        PlaySessionState::Playing => "Playing",
        PlaySessionState::Paused => "Paused",
        PlaySessionState::Stepping => "Stepping",
        PlaySessionState::Stopping => "Stopping",
        PlaySessionState::Failed => "Failed",
    }
}

pub fn play_chrome_state(state: PlaySessionState) -> PlayChromeState {
    PlayChromeState {
        playing: state.is_active(),
        paused: state.is_paused(),
        can_enter: state.can_enter(),
        can_stop: state.can_stop(),
        can_pause: state.can_toggle_pause(),
        can_step: play_can_step_one_state(state),
        label: play_session_state_label(state),
    }
}

#[cfg(test)]
#[path = "../tests/presentation/play.rs"]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PlaySessionState {
    Stopped,
    Starting,
    Playing,
    Paused,
    Stepping,
    Stopping,
    Failed,
}

impl PlaySessionState {
    pub(super) fn is_active(self) -> bool {
        matches!(
            self,
            PlaySessionState::Starting
                | PlaySessionState::Playing
                | PlaySessionState::Paused
                | PlaySessionState::Stepping
                | PlaySessionState::Stopping
        )
    }

    pub(super) fn is_paused(self) -> bool {
        matches!(self, PlaySessionState::Paused)
    }

    pub(super) fn can_enter(self) -> bool {
        matches!(self, PlaySessionState::Stopped | PlaySessionState::Failed)
    }

    pub(super) fn can_stop(self) -> bool {
        self.is_active()
    }

    pub(super) fn can_toggle_pause(self) -> bool {
        matches!(self, PlaySessionState::Playing | PlaySessionState::Paused)
    }

    pub(super) fn toggled_pause(self) -> Option<Self> {
        match self {
            PlaySessionState::Playing => Some(PlaySessionState::Paused),
            PlaySessionState::Paused => Some(PlaySessionState::Playing),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct PlayChromeState {
    pub(super) playing: bool,
    pub(super) paused: bool,
    pub(super) can_enter: bool,
    pub(super) can_stop: bool,
    pub(super) can_pause: bool,
    pub(super) can_step: bool,
    pub(super) label: &'static str,
}

pub(super) fn play_should_step_state(state: PlaySessionState) -> bool {
    state == PlaySessionState::Playing
}

pub(super) fn play_can_step_one_state(state: PlaySessionState) -> bool {
    state == PlaySessionState::Paused
}

pub(super) fn viewport_should_consume_play_snapshot(state: PlaySessionState) -> bool {
    state.is_active()
}

pub(super) fn play_session_state_label(state: PlaySessionState) -> &'static str {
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

pub(super) fn play_chrome_state(state: PlaySessionState) -> PlayChromeState {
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

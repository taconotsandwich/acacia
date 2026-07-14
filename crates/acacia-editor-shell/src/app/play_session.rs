use std::cell::RefCell;
use std::rc::Rc;

use slint::{ComponentHandle, SharedString};

use crate::{EditorBridge, MainWindow};

use super::dock_floating::for_each_floating_window;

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

pub(super) fn play_failure_state(backend_active: bool) -> PlaySessionState {
    if backend_active {
        PlaySessionState::Stopping
    } else {
        PlaySessionState::Failed
    }
}

pub(super) fn play_cleanup_failure(
    context: &str,
    cleanup_error: Option<String>,
    backend_active: bool,
) -> Option<String> {
    match cleanup_error {
        Some(error) => Some(format!("{context} cleanup failed: {error}")),
        None if backend_active => Some(format!(
            "{context} cleanup did not release the runtime session"
        )),
        None => None,
    }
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

fn apply_play_chrome_state(bridge: &EditorBridge<'_>, chrome: PlayChromeState) {
    bridge.set_is_playing(chrome.playing);
    bridge.set_is_paused(chrome.paused);
    bridge.set_play_state_label(SharedString::from(chrome.label));
    bridge.set_can_enter_play(chrome.can_enter);
    bridge.set_can_stop_play(chrome.can_stop);
    bridge.set_can_pause_play(chrome.can_pause);
    bridge.set_can_step_frame(chrome.can_step);
}

fn sync_play_state_surfaces(window: &MainWindow, state: PlaySessionState) {
    let chrome = play_chrome_state(state);
    let bridge = window.global::<EditorBridge>();
    apply_play_chrome_state(&bridge, chrome);
    for_each_floating_window(|floating| {
        let bridge = floating.global::<EditorBridge>();
        apply_play_chrome_state(&bridge, chrome);
    });
}

pub(super) fn set_play_session_state(
    window: &MainWindow,
    state: &Rc<RefCell<PlaySessionState>>,
    playing: &Rc<RefCell<bool>>,
    paused: &Rc<RefCell<bool>>,
    next: PlaySessionState,
) {
    *state.borrow_mut() = next;
    let playing_now = next.is_active();
    let paused_now = next.is_paused();
    *playing.borrow_mut() = playing_now;
    *paused.borrow_mut() = paused_now;
    sync_play_state_surfaces(window, next);
}

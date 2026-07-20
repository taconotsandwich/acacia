use acacia_editor::play::PlaySessionState;
use slint::{ComponentHandle, SharedString};

use crate::{EditorBridge, MainWindow};

use super::floating_windows::FloatingWindows;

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

fn apply_play_chrome_state(bridge: &EditorBridge<'_>, chrome: PlayChromeState) {
    bridge.set_is_playing(chrome.playing);
    bridge.set_is_paused(chrome.paused);
    bridge.set_play_state_label(SharedString::from(chrome.label));
    bridge.set_can_enter_play(chrome.can_enter);
    bridge.set_can_stop_play(chrome.can_stop);
    bridge.set_can_pause_play(chrome.can_pause);
    bridge.set_can_step_frame(chrome.can_step);
}

fn sync_play_state_surfaces(
    window: &MainWindow,
    floating_windows: &FloatingWindows,
    state: PlaySessionState,
) {
    let chrome = play_chrome_state(state);
    let bridge = window.global::<EditorBridge>();
    apply_play_chrome_state(&bridge, chrome);
    floating_windows.for_each(|floating| {
        let bridge = floating.global::<EditorBridge>();
        apply_play_chrome_state(&bridge, chrome);
    });
}

pub(super) fn sync_play_session_state(
    window: &MainWindow,
    floating_windows: &FloatingWindows,
    state: PlaySessionState,
) {
    sync_play_state_surfaces(window, floating_windows, state);
}

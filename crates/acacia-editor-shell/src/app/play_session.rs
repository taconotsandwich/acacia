use acacia_editor::play::PlaySessionState;
use slint::{ComponentHandle, SharedString};

use crate::{EditorBridge, MainWindow};

use super::floating_windows::FloatingWindows;

use acacia_editor::presentation::play::{play_chrome_state, PlayChromeState};

pub(super) fn apply_play_chrome_state(bridge: &EditorBridge<'_>, chrome: PlayChromeState) {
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

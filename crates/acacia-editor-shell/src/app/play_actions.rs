use crate::MainWindow;

use super::ActionContext;
mod control;
pub(super) mod presentation;
mod session;

pub(super) fn wire_play_actions(window: &MainWindow, actions: &ActionContext) {
    session::wire_play_session_actions(window, actions);
    control::wire_play_control_actions(window, actions);
}

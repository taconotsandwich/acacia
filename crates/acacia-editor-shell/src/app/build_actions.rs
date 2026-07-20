use crate::MainWindow;

use super::ActionContext;

mod platform;
mod tasks;
mod window;

pub(super) fn wire_build_actions(window: &MainWindow, actions: &ActionContext) {
    window::wire_build_window_actions(window, actions);
    platform::wire_platform_build_actions(window, actions);
    tasks::wire_build_task_actions(window, actions);
}

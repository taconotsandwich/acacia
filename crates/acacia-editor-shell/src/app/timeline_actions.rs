use super::ActionContext;
use crate::MainWindow;

mod create;
mod edit;
mod scrub;

pub(super) fn wire_timeline_actions(window: &MainWindow, actions: &ActionContext) {
    create::wire_timeline_create_actions(window, actions);
    edit::wire_timeline_edit_actions(window, actions);
    scrub::wire_timeline_scrub_actions(window, actions);
}

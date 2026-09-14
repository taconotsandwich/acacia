use acacia_editor_protocol::{routes::TimelineScrubAction, EditorHostResponse};

use super::{action_context::ActionContext, push_console_error};
use crate::MainWindow;

pub(super) fn live_timeline_scrub(
    window: &MainWindow,
    actions: &ActionContext,
    action: TimelineScrubAction,
) -> EditorHostResponse {
    let update = actions
        .render()
        .scrub_timeline(&actions.session().borrow(), action);
    #[cfg(feature = "editor-package-acacia-timeline")]
    if let Some(time) = update.playhead {
        let selection = actions.session().borrow_mut().scrub_timeline(time);
        super::timeline_actions::present_selection(window, actions, &selection);
    }
    for error in update.restore_errors {
        push_console_error(
            window,
            actions.session(),
            actions.ui().floating_windows(),
            error,
            "editor",
        );
    }
    update.response
}

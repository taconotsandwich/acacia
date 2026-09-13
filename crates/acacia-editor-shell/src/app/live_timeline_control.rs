use acacia_editor_protocol::{routes::TimelineScrubAction, EditorHostResponse};
#[cfg(feature = "editor-package-acacia-timeline")]
use slint::ComponentHandle;

use super::{action_context::ActionContext, push_console_error};
use crate::MainWindow;
#[cfg(feature = "editor-package-acacia-timeline")]
use crate::TimelineContract;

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
        window
            .global::<TimelineContract>()
            .set_timeline_playhead_s(time);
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

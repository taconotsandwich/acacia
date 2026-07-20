use acacia_editor::session::EditorJobId;
use slint::ComponentHandle;

use crate::MainWindow;

use super::super::command_helpers::run_command;
use super::super::console::push_console_error;
use super::super::ActionContext;

pub(super) fn wire_build_task_actions(window: &MainWindow, context: &ActionContext) {
    let bridge = window.global::<crate::EditorActions>();

    bridge.on_build_scripts({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let start =
                context
                    .background()
                    .start_script_build(&window, context.session(), context.ui());
            if start.job_id.is_none() {
                push_console_error(
                    &window,
                    context.session(),
                    context.ui().floating_windows(),
                    start.result.message,
                    "build",
                );
            }
        }
    });

    bridge.on_cancel_job({
        let context = context.clone();
        let weak = window.as_weak();
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            context.background().cancel_job(
                &window,
                context.session(),
                context.ui(),
                EditorJobId::from_u64(id as u64),
            );
        }
    });

    bridge.on_clear_finished_jobs({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, |session| session.clear_finished_jobs());
        }
    });
}

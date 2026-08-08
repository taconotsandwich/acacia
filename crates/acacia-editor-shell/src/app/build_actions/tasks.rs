use acacia_editor::session::EditorJobId;
use slint::ComponentHandle;

use super::super::action_surface::ActionSurface;
use super::super::command_helpers::run_command;
use super::super::console::push_console_error;
use super::super::ActionContext;

pub(super) fn wire_build_task_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let bridge = surface.global::<crate::EditorActions>();
    let tasks = surface.global::<crate::TasksContract>();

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

    tasks.on_cancel_job({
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

    tasks.on_clear_finished_jobs({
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

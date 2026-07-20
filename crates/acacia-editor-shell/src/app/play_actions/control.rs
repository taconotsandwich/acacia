use acacia_editor_protocol::routes::PlayAction;
use slint::ComponentHandle;

use crate::MainWindow;

use super::super::console::push_console_error;
use super::super::ActionContext;

pub(super) fn wire_play_control_actions(window: &MainWindow, context: &ActionContext) {
    let actions = window.global::<crate::EditorActions>();

    actions.on_pause_play({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if let Err(error) = context
                .play_presentation()
                .toggle_pause(&window, context.ui().floating_windows())
            {
                push_console_error(
                    &window,
                    context.session(),
                    context.ui().floating_windows(),
                    error,
                    "play",
                );
            }
        }
    });

    actions.on_step_frame({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if !context.play_presentation().can_step_once() {
                return;
            }
            if let Err(error) = context.play_presentation().apply(
                &window,
                context.ui().floating_windows(),
                PlayAction::Step,
            ) {
                push_console_error(
                    &window,
                    context.session(),
                    context.ui().floating_windows(),
                    error,
                    "play",
                );
            }
        }
    });
}

use acacia_editor_protocol::routes::PlayAction;
use slint::ComponentHandle;

use super::super::action_surface::ActionSurface;
use super::super::console::push_console_error;
use super::super::ActionContext;

pub(super) fn wire_play_control_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let actions = surface.global::<crate::EditorActions>();

    actions.on_pause_play({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if let Err(error) = super::presentation::present(
                &window,
                context.ui().floating_windows(),
                context.play_presentation(),
                |play, _| play.toggle_pause(),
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
            if let Err(error) = super::presentation::present(
                &window,
                context.ui().floating_windows(),
                context.play_presentation(),
                |play, surface| play.apply(surface, PlayAction::Step),
            ) {
                push_console_error(
                    &window,
                    context.session(),
                    context.ui().floating_windows(),
                    error.to_string(),
                    "play",
                );
            }
        }
    });
}

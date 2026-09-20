use super::action_surface::ActionSurface;
use super::ActionContext;

mod platform;
mod tasks;
mod window;

pub(super) fn wire_build_actions(surface: ActionSurface<'_>, actions: &ActionContext) {
    window::wire_build_window_actions(surface, actions);
    platform::wire_platform_build_actions(surface, actions);
    tasks::wire_build_task_actions(surface, actions);
}

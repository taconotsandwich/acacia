use super::action_surface::ActionSurface;
use super::ActionContext;
mod control;
pub(super) mod presentation;
pub(in crate::app) mod script_prompt;
mod session;

pub(super) fn wire_play_actions(surface: ActionSurface<'_>, actions: &ActionContext) {
    session::wire_play_session_actions(surface, actions);
    control::wire_play_control_actions(surface, actions);
}

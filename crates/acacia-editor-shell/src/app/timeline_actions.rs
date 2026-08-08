use super::action_surface::ActionSurface;
use super::ActionContext;

mod create;
mod edit;
mod scrub;

pub(super) fn wire_timeline_actions(surface: ActionSurface<'_>, actions: &ActionContext) {
    create::wire_timeline_create_actions(surface, actions);
    edit::wire_timeline_edit_actions(surface, actions);
    scrub::wire_timeline_scrub_actions(surface, actions);
}

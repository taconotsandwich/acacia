mod projects;
mod world;

use super::action_surface::ActionSurface;
use super::ActionContext;

pub(super) fn wire_project_actions(surface: ActionSurface<'_>, actions: &ActionContext) {
    world::wire_world_file_actions(surface, actions);
    projects::wire_project_file_actions(surface, actions);
}

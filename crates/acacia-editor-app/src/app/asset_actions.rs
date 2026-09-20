use super::action_surface::ActionSurface;
use super::asset_create_actions::wire_asset_create_actions;
use super::ActionContext;

mod browser;
mod edit;
mod world;

pub(super) fn wire_asset_actions(surface: ActionSurface<'_>, actions: &ActionContext) {
    browser::wire_asset_browser_actions(surface, actions);
    wire_asset_create_actions(surface, actions);
    edit::wire_asset_edit_actions(surface, actions);
    world::wire_asset_world_actions(surface, actions);
}

use super::action_surface::ActionSurface;
use super::ActionContext;

mod core;
mod packages;

pub(super) fn wire_asset_create_actions(surface: ActionSurface<'_>, actions: &ActionContext) {
    core::wire_core_asset_create_actions(surface, actions);
    packages::wire_package_asset_create_actions(surface, actions);
}

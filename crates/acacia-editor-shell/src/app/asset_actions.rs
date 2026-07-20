use crate::MainWindow;

use super::asset_create_actions::wire_asset_create_actions;
use super::ActionContext;

mod browser;
mod edit;
mod world;

pub(super) use world::{asset_drag_id, asset_drag_payload};

pub(super) fn wire_asset_actions(window: &MainWindow, actions: &ActionContext) {
    browser::wire_asset_browser_actions(window, actions);
    wire_asset_create_actions(window, actions);
    edit::wire_asset_edit_actions(window, actions);
    world::wire_asset_world_actions(window, actions);
}

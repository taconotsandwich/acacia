use super::ActionContext;
use crate::MainWindow;

mod core;
mod packages;

pub(super) fn wire_asset_create_actions(window: &MainWindow, actions: &ActionContext) {
    core::wire_core_asset_create_actions(window, actions);
    packages::wire_package_asset_create_actions(window, actions);
}

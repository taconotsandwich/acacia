use crate::MainWindow;

use super::asset_structure_actions::wire_asset_structure_actions;
use super::ActionContext;

mod context;
mod hierarchy;
mod nodes;

#[cfg(any(test, feature = "acceptance-hierarchy-driver"))]
pub(super) use hierarchy::install_drop_node_dispatch;

pub(super) fn wire_world_actions(window: &MainWindow, actions: &ActionContext) {
    context::wire_world_context_actions(window, actions);
    nodes::wire_world_node_actions(window, actions);
    hierarchy::wire_world_hierarchy_actions(window, actions);
    wire_asset_structure_actions(window, actions);
}

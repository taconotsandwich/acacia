use crate::MainWindow;

use super::inspector_component_actions::wire_component_inspector_actions;
use super::inspector_layer_mask_actions::wire_layer_mask_actions;
use super::inspector_node_asset_actions::wire_node_asset_inspector_actions;
use super::inspector_reference_actions::wire_reference_picker_actions;
#[cfg(feature = "editor-package-acacia-ui")]
use super::inspector_ui_actions::wire_ui_document_inspector_actions;
use super::ActionContext;

mod fields;
mod overrides;
mod reparent;
mod view;

pub(super) fn wire_inspector_actions(window: &MainWindow, actions: &ActionContext) {
    fields::wire_inspector_field_actions(window, actions);

    #[cfg(feature = "editor-package-acacia-ui")]
    wire_ui_document_inspector_actions(window, actions);

    wire_node_asset_inspector_actions(window, actions);
    wire_layer_mask_actions(window, actions);
    view::wire_inspector_view_actions(window, actions);
    wire_reference_picker_actions(window, actions);
    wire_component_inspector_actions(window, actions);
    overrides::wire_instance_override_actions(window, actions);
    reparent::wire_inspector_reparent_actions(window, actions);
}

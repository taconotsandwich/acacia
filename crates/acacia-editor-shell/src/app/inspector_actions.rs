use super::action_surface::ActionSurface;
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

pub(super) fn wire_inspector_actions(surface: ActionSurface<'_>, actions: &ActionContext) {
    fields::wire_inspector_field_actions(surface, actions);

    #[cfg(feature = "editor-package-acacia-ui")]
    wire_ui_document_inspector_actions(surface, actions);

    wire_node_asset_inspector_actions(surface, actions);
    wire_layer_mask_actions(surface, actions);
    view::wire_inspector_view_actions(surface, actions);
    wire_reference_picker_actions(surface, actions);
    wire_component_inspector_actions(surface, actions);
    overrides::wire_instance_override_actions(surface, actions);
    reparent::wire_inspector_reparent_actions(surface, actions);
}

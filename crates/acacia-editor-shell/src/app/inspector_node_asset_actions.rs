use slint::ComponentHandle;

use crate::AssetStructureContract;

use super::action_surface::ActionSurface;
use super::command_helpers::run_command;
use super::ActionContext;

pub(super) fn wire_node_asset_inspector_actions(
    surface: ActionSurface<'_>,
    context: &ActionContext,
) {
    let window = surface.main_window();
    let inspector = surface.global::<crate::InspectorContract>();

    inspector.on_edit_node_asset_field({
        let context = context.clone();
        let weak = window.as_weak();
        move |asset, node, field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let panel = window.global::<AssetStructureContract>();
            panel.set_asset_structure_selected_asset_id(asset.clone());
            panel.set_asset_structure_selected_id(node.clone());
            let asset = asset.to_string();
            let node = node.to_string();
            let field = field.to_string();
            let value = value.to_string();
            run_command(&context, &window, move |session| {
                session.set_node_asset_node_field(&asset, &node, &field, &value)
            });
        }
    });
}

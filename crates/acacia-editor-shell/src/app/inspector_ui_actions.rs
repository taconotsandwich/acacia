use acacia_editor::state::DropPosition;
use slint::{ComponentHandle, Model, SharedString};

use crate::{AssetStructureContract, EditorBridge};

use super::action_surface::ActionSurface;
use super::command_helpers::run_command;
use super::surface_sync::{sync_hierarchies_surfaces, sync_inspector_surfaces};
use super::{apply_refresh, ActionContext, VIEWPORT_SINGLE_FRAME_REQUEST};

pub(super) fn wire_ui_document_inspector_actions(
    surface: ActionSurface<'_>,
    context: &ActionContext,
) {
    let window = surface.main_window();
    let inspector = surface.global::<crate::InspectorContract>();
    let panel = surface.global::<AssetStructureContract>();

    inspector.on_select_ui_element({
        let context = context.clone();
        let weak = window.as_weak();
        move |asset, element| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            let panel = window.global::<AssetStructureContract>();
            panel.set_asset_structure_selected_asset_id(asset.clone());
            panel.set_asset_structure_selected_id(element.clone());
            bridge.set_ui_document_selected_asset_id(asset);
            bridge.set_ui_document_selected_element_id(element);
            let snapshot = context.session().borrow().snapshot();
            sync_inspector_surfaces(&window, context.ui().floating_windows(), &snapshot);
            sync_hierarchies_surfaces(&window, context.ui().floating_windows(), &snapshot);
            context
                .render()
                .request_asset_preview(VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    });

    inspector.on_edit_ui_element_field({
        let context = context.clone();
        let weak = window.as_weak();
        move |asset, element, field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            let panel = window.global::<AssetStructureContract>();
            bridge.set_ui_document_selected_asset_id(asset.clone());
            bridge.set_ui_document_selected_element_id(element.clone());
            panel.set_asset_structure_selected_asset_id(asset.clone());
            panel.set_asset_structure_selected_id(element.clone());
            let asset = asset.to_string();
            let element = element.to_string();
            let field = field.to_string();
            let value = value.to_string();
            run_command(&context, &window, move |session| {
                session.set_ui_document_element_field(&asset, &element, &field, &value)
            });
        }
    });

    inspector.on_edit_ui_stylesheet_field({
        let context = context.clone();
        let weak = window.as_weak();
        move |asset, href, field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            let panel = window.global::<AssetStructureContract>();
            bridge.set_ui_document_selected_asset_id(asset.clone());
            panel.set_asset_structure_selected_asset_id(asset.clone());
            let asset = asset.to_string();
            let href = href.to_string();
            let field = field.to_string();
            let value = value.to_string();
            run_command(&context, &window, move |session| {
                session.set_ui_document_stylesheet_field(&asset, &href, &field, &value)
            });
        }
    });

    inspector.on_edit_ui_style_property({
        let context = context.clone();
        let weak = window.as_weak();
        move |asset, element, property, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            let panel = window.global::<AssetStructureContract>();
            bridge.set_ui_document_selected_asset_id(asset.clone());
            bridge.set_ui_document_selected_element_id(element.clone());
            panel.set_asset_structure_selected_asset_id(asset.clone());
            panel.set_asset_structure_selected_id(element.clone());
            let asset = asset.to_string();
            let element = element.to_string();
            let property = property.to_string();
            let value = value.to_string();
            run_command(&context, &window, move |session| {
                session.set_ui_document_style_property(&asset, &element, &property, &value)
            });
        }
    });

    inspector.on_edit_css_stylesheet_field({
        let context = context.clone();
        let weak = window.as_weak();
        move |asset, field, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let panel = window.global::<AssetStructureContract>();
            panel.set_asset_structure_selected_asset_id(asset.clone());
            panel.set_asset_structure_selected_id(field.clone());
            let asset = asset.to_string();
            let field = field.to_string();
            let value = value.to_string();
            run_command(&context, &window, move |session| {
                session.set_css_stylesheet_field(&asset, &field, &value)
            });
        }
    });

    panel.on_insert_ui_template({
        let context = context.clone();
        let weak = window.as_weak();
        move |asset, parent, template| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            let panel = window.global::<AssetStructureContract>();
            let asset_id = asset.to_string();
            let parent_id = parent.to_string();
            let template_key = template.to_string();
            let (result, inserted_id) = {
                let mut session = context.session().borrow_mut();
                session.insert_ui_document_template(&asset_id, &parent_id, &template_key)
            };
            if result.is_success() {
                if let Some(inserted_id) = inserted_id {
                    bridge.set_ui_document_selected_asset_id(SharedString::from(asset_id.as_str()));
                    bridge.set_ui_document_selected_element_id(SharedString::from(
                        inserted_id.as_str(),
                    ));
                    panel.set_asset_structure_selected_asset_id(SharedString::from(
                        asset_id.as_str(),
                    ));
                    panel.set_asset_structure_selected_id(SharedString::from(inserted_id.as_str()));
                }
            }
            apply_refresh(&window, &context, &result.refresh_hints);
        }
    });

    panel.on_drop_ui_element({
        let context = context.clone();
        let weak = window.as_weak();
        move |source_id, target_index, zone| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let panel = window.global::<AssetStructureContract>();
            panel.set_ui_element_drag_active(false);
            let asset_id = panel.get_asset_structure_selected_asset_id().to_string();
            let source_id = source_id.to_string();
            let Some(target) = panel
                .get_asset_structure_rows()
                .row_data(target_index.max(0) as usize)
            else {
                return;
            };
            let target_id = target.id.to_string();
            if asset_id.is_empty() || source_id.is_empty() || target_id.is_empty() {
                return;
            }
            let position = match zone {
                0 => DropPosition::Before,
                2 => DropPosition::After,
                _ => DropPosition::Inside,
            };
            run_command(&context, &window, move |session| {
                session.move_ui_element(&asset_id, &source_id, &target_id, position)
            });
        }
    });

    panel.on_delete_ui_element({
        let context = context.clone();
        let weak = window.as_weak();
        move |asset, element| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let asset = asset.to_string();
            let element = element.to_string();
            if asset.is_empty() || element.is_empty() {
                return;
            }
            run_command(&context, &window, move |session| {
                session.delete_ui_element(&asset, &element)
            });
        }
    });

    panel.on_duplicate_ui_element({
        let context = context.clone();
        let weak = window.as_weak();
        move |asset, element| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            let panel = window.global::<AssetStructureContract>();
            let asset_id = asset.to_string();
            let element_id = element.to_string();
            if asset_id.is_empty() || element_id.is_empty() {
                return;
            }
            let (result, new_id) = {
                let mut session = context.session().borrow_mut();
                session.duplicate_ui_element(&asset_id, &element_id)
            };
            if result.is_success() {
                if let Some(new_id) = new_id {
                    bridge.set_ui_document_selected_asset_id(SharedString::from(asset_id.as_str()));
                    bridge.set_ui_document_selected_element_id(SharedString::from(new_id.as_str()));
                    panel.set_asset_structure_selected_asset_id(SharedString::from(
                        asset_id.as_str(),
                    ));
                    panel.set_asset_structure_selected_id(SharedString::from(new_id.as_str()));
                }
            }
            apply_refresh(&window, &context, &result.refresh_hints);
        }
    });

    panel.on_rename_ui_element({
        let context = context.clone();
        let weak = window.as_weak();
        move |value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let panel = window.global::<AssetStructureContract>();
            let asset = panel.get_asset_structure_selected_asset_id().to_string();
            let element = panel.get_asset_structure_selected_id().to_string();
            if asset.is_empty() || element.is_empty() {
                return;
            }
            let value = value.to_string();
            run_command(&context, &window, move |session| {
                session.rename_ui_element_id(&asset, &element, &value)
            });
        }
    });

    inspector.on_prepare_ui_document_authoring({
        let context = context.clone();
        let weak = window.as_weak();
        move |asset| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let asset_id = asset.to_string();
            run_command(&context, &window, move |session| {
                session.prepare_ui_document_authoring_ids(&asset_id)
            });
        }
    });

    inspector.on_toggle_ui_document_section({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            bridge.set_ui_document_section_collapsed(!bridge.get_ui_document_section_collapsed());
            let snapshot = context.session().borrow().snapshot();
            sync_inspector_surfaces(&window, context.ui().floating_windows(), &snapshot);
        }
    });
}

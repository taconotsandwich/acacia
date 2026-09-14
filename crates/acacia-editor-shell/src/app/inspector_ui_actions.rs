use acacia_editor::state::DropPosition;
use slint::{ComponentHandle, Model};

use crate::AssetStructureContract;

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
            context
                .session()
                .borrow_mut()
                .presentation_mut()
                .select_ui_element(asset.as_str(), element.as_str());

            let snapshot = context.session().borrow().snapshot();
            sync_inspector_surfaces(&window, context.ui().floating_windows(), &snapshot);
            sync_hierarchies_surfaces(&window, context.ui().floating_windows(), &snapshot);
            context
                .render()
                .request_asset_preview(VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    });

    panel.on_insert_ui_template({
        let context = context.clone();
        let weak = window.as_weak();
        move |asset, parent, template| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let asset_id = asset.to_string();
            let parent_id = parent.to_string();
            let template_key = template.to_string();
            let (result, inserted_id) = {
                let mut session = context.session().borrow_mut();
                session.insert_ui_document_template(&asset_id, &parent_id, &template_key)
            };
            if result.is_success() {
                if let Some(inserted_id) = inserted_id {
                    context
                        .session()
                        .borrow_mut()
                        .presentation_mut()
                        .select_ui_element(&asset_id, &inserted_id);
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
            let asset_id = context.session().borrow().snapshot().selected_asset_id;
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
                    context
                        .session()
                        .borrow_mut()
                        .presentation_mut()
                        .select_ui_element(&asset_id, &new_id);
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
            let snapshot = context.session().borrow().snapshot();
            let structure =
                acacia_editor::presentation::asset_structure::AssetStructurePanel::from_snapshot(
                    &snapshot,
                );
            let asset = structure.asset_id;
            let element = structure.selected_id;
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
            let mut session = context.session().borrow_mut();
            let view = &mut session.presentation_mut().inspector.ui_document;
            view.collapsed = !view.collapsed;
            drop(session);
            let snapshot = context.session().borrow().snapshot();
            sync_inspector_surfaces(&window, context.ui().floating_windows(), &snapshot);
        }
    });
}

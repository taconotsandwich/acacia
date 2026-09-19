use acacia_editor::state::DropPosition;
use slint::ComponentHandle;

use crate::AssetStructureContract;

use super::action_surface::ActionSurface;
use super::command_helpers::run_command;
use super::surface_sync::{sync_hierarchies_surfaces, sync_inspector_surfaces};
use super::{ActionContext, VIEWPORT_SINGLE_FRAME_REQUEST};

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
            run_command(&context, &window, |session| {
                session
                    .insert_ui_document_template(asset.as_str(), parent.as_str(), template.as_str())
                    .0
            });
        }
    });

    panel.on_begin_ui_element_drag({
        let context = context.clone();
        move |source| {
            context
                .session()
                .borrow_mut()
                .begin_ui_element_drag(source.as_str())
        }
    });
    panel.on_cancel_ui_element_drag({
        let context = context.clone();
        move || context.session().borrow_mut().cancel_ui_element_drag()
    });
    panel.on_drop_ui_element({
        let context = context.clone();
        let weak = window.as_weak();
        let own_surface = surface.handle();
        move |index, zone| {
            own_surface.clear_tree_drag();
            let Some(window) = weak.upgrade() else {
                return;
            };
            let position = match zone {
                0 => DropPosition::Before,
                2 => DropPosition::After,
                _ => DropPosition::Inside,
            };
            run_command(&context, &window, |session| {
                session.finish_ui_element_drag(index, position)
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
            run_command(&context, &window, |session| {
                session
                    .duplicate_ui_element(asset.as_str(), element.as_str())
                    .0
            });
        }
    });

    panel.on_begin_ui_element_rename({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            context.session().borrow_mut().begin_ui_element_rename();
            let snapshot = context.session().borrow().snapshot();
            sync_hierarchies_surfaces(&window, context.ui().floating_windows(), &snapshot);
        }
    });
    panel.on_cancel_ui_element_rename({
        let context = context.clone();
        let weak = window.as_weak();
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            context.session().borrow_mut().cancel_rename(
                acacia_editor::presentation::rename::RenameKind::UiElement,
                &id,
            );
            let snapshot = context.session().borrow().snapshot();
            sync_hierarchies_surfaces(&window, context.ui().floating_windows(), &snapshot);
        }
    });
    panel.on_rename_ui_element({
        let context = context.clone();
        let weak = window.as_weak();
        move |asset, element, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, |session| {
                session.finish_ui_element_rename(&asset, &element, &value)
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

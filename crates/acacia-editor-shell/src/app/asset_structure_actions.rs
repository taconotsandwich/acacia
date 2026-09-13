use slint::ComponentHandle;

use crate::{AssetStructureContract, EditorBridge};

use super::action_surface::ActionSurface;
use super::model_helpers::{id_vec, string_model};
use super::surface_sync::{sync_hierarchies_surfaces, sync_inspector_surfaces};
#[cfg(feature = "editor-package-acacia-ui")]
use super::VIEWPORT_SETTLE_FRAME_REQUESTS;
use super::{ActionContext, VIEWPORT_SINGLE_FRAME_REQUEST};
#[cfg(feature = "editor-package-acacia-ui")]
use acacia_editor_host::viewport_preview::is_ui_document_preview_asset;

pub(super) fn wire_asset_structure_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let panel = surface.global::<AssetStructureContract>();

    panel.on_asset_structure_filter_changed({
        let context = context.clone();
        let weak = window.as_weak();
        move |value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            window
                .global::<AssetStructureContract>()
                .set_asset_structure_filter(value);
            let snapshot = context.session().borrow().snapshot();
            sync_hierarchies_surfaces(&window, context.ui().floating_windows(), &snapshot);
            context
                .render()
                .request_asset_preview(VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    });

    panel.on_toggle_asset_structure_expand({
        let context = context.clone();
        let weak = window.as_weak();
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let panel = window.global::<AssetStructureContract>();
            let id = id.to_string();
            let mut collapsed = id_vec(&panel.get_asset_structure_collapsed());
            if let Some(pos) = collapsed.iter().position(|existing| *existing == id) {
                collapsed.remove(pos);
            } else {
                collapsed.push(id);
            }
            panel.set_asset_structure_collapsed(string_model(collapsed));
            let snapshot = context.session().borrow().snapshot();
            sync_hierarchies_surfaces(&window, context.ui().floating_windows(), &snapshot);
            context
                .render()
                .request_asset_preview(VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    });

    panel.on_select_asset_structure_row({
        let context = context.clone();
        let weak = window.as_weak();
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let panel = window.global::<AssetStructureContract>();
            #[cfg(feature = "editor-package-acacia-ui")]
            let asset = panel.get_asset_structure_selected_asset_id();
            panel.set_asset_structure_selected_id(id.clone());
            let snapshot = context.session().borrow().snapshot();
            #[cfg(feature = "editor-package-acacia-ui")]
            if snapshot
                .assets
                .iter()
                .any(|entry| entry.id == asset.as_str() && is_ui_document_preview_asset(entry))
            {
                let bridge = window.global::<EditorBridge>();
                bridge.set_ui_document_selected_asset_id(asset);
                bridge.set_ui_document_selected_element_id(id);
            }
            sync_hierarchies_surfaces(&window, context.ui().floating_windows(), &snapshot);
            sync_inspector_surfaces(&window, context.ui().floating_windows(), &snapshot);
            context
                .render()
                .request_asset_preview(VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    });

    #[cfg(feature = "editor-package-acacia-ui")]
    {
        let preview = surface.global::<crate::AssetPreviewContract>();
        preview.on_set_asset_preview_ui_mode({
            let context = context.clone();
            let weak = window.as_weak();
            move |mode| {
                let Some(window) = weak.upgrade() else {
                    return;
                };
                let mode = mode.clamp(0, 3);
                let preview = window.global::<crate::AssetPreviewContract>();
                preview.set_asset_preview_ui_mode(mode);
                let snapshot = context.session().borrow().snapshot();
                sync_hierarchies_surfaces(&window, context.ui().floating_windows(), &snapshot);
                context
                    .render()
                    .request_asset_preview(VIEWPORT_SETTLE_FRAME_REQUESTS);
            }
        });
    }
}

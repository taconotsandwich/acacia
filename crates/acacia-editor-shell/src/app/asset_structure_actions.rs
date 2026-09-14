use slint::ComponentHandle;

use crate::AssetStructureContract;

use super::action_surface::ActionSurface;
use super::command_helpers::run_command;
use super::surface_sync::sync_hierarchies_surfaces;
#[cfg(feature = "editor-package-acacia-ui")]
use super::VIEWPORT_SETTLE_FRAME_REQUESTS;
use super::{ActionContext, VIEWPORT_SINGLE_FRAME_REQUEST};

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
            context
                .session()
                .borrow_mut()
                .presentation_mut()
                .asset_structure
                .filter = value.to_string();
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
            context
                .session()
                .borrow_mut()
                .presentation_mut()
                .asset_structure
                .toggle(id.as_str());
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
            run_command(&context, &window, |session| {
                session.select_asset_structure_row(id.as_str())
            });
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
                context
                    .session()
                    .borrow_mut()
                    .presentation_mut()
                    .ui_preview_mode = super::viewport_preview::ui_document_preview_mode(mode);
                let snapshot = context.session().borrow().snapshot();
                sync_hierarchies_surfaces(&window, context.ui().floating_windows(), &snapshot);
                context
                    .render()
                    .request_asset_preview(VIEWPORT_SETTLE_FRAME_REQUESTS);
            }
        });
    }
}

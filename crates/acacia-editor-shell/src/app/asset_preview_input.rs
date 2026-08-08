use slint::ComponentHandle;

use crate::AssetPreviewContract;

use super::action_context::ActionContext;
use super::action_surface::ActionSurface;

/// Wire click-to-select for the rendered UIDocument Asset Preview.
///
/// The panel converts a click into a normalized preview-texture coordinate and
/// emits `preview-pick-element`; here the preview renderer hit-tests that point
/// against its single canvas and drives the same selection path the Asset
/// Structure outline uses, so a preview click and an outline click are
/// indistinguishable downstream. A miss changes nothing, matching the outline's
/// empty-space left-click.
pub(super) fn wire_asset_preview_input(surface: ActionSurface<'_>, actions: &ActionContext) {
    let window = surface.main_window();
    let preview = surface.global::<AssetPreviewContract>();
    let actions = actions.clone();
    let weak = window.as_weak();
    preview.on_preview_pick_element(move |nx, ny| {
        let Some(window) = weak.upgrade() else {
            return;
        };
        let preview = window.global::<AssetPreviewContract>();
        if !preview.get_asset_preview_ui_document() {
            return;
        }
        let picked = actions.render().pick_asset_preview_element([nx, ny]);
        if let Some(id) = picked {
            window
                .global::<crate::AssetStructureContract>()
                .invoke_select_asset_structure_row(slint::SharedString::from(id.as_str()));
        }
    });
}

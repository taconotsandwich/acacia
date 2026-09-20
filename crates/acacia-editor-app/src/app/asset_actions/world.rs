use acacia_editor::session::WorldAssetTarget;
use slint::ComponentHandle;

use super::super::action_surface::ActionSurface;
use super::super::command_helpers::run_command;
use super::super::ActionContext;

/// Marker prefix carried in an asset drag's plain-text payload. Slint 1.17
/// made drag payloads opaque `data-transfer` values built and read session-side;
/// this prefix replaces the pre-1.17 `application/x-acacia-asset` mime-type
/// check with the same single constant marker.
const ASSET_DRAG_MARKER: &str = "application/x-acacia-asset:";

/// Build the `data-transfer` payload for an Assets-panel drag: the marker
/// prefix plus the asset id, carried as plain text.
pub(in crate::app) fn asset_drag_payload(asset_id: &str) -> slint::DataTransfer {
    slint::DataTransfer::from(slint::SharedString::from(format!(
        "{ASSET_DRAG_MARKER}{asset_id}"
    )))
}

/// Extract the asset id from a hovering or dropped `data-transfer`, or ""
/// when the transfer is not an acacia asset drag (e.g. a dock-tab panel drag
/// or a payload from outside the editor).
pub(in crate::app) fn asset_drag_id(data: &slint::DataTransfer) -> slint::SharedString {
    data.plain_text()
        .ok()
        .and_then(|text| {
            text.strip_prefix(ASSET_DRAG_MARKER)
                .map(slint::SharedString::from)
        })
        .unwrap_or_default()
}

pub(super) fn wire_asset_world_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let bridge = surface.global::<crate::EditorActions>();
    let panel = surface.global::<crate::WorldHierarchyContract>();
    let assets = surface.global::<crate::AssetsContract>();
    let viewport = surface.global::<crate::ViewportContract>();
    assets.on_asset_drag_payload(|asset_id| asset_drag_payload(asset_id.as_str()));
    bridge.on_asset_drag_id(|data| asset_drag_id(&data));

    assets.on_instantiate_node_asset({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, |session| {
                session.instantiate_selected_node_asset()
            });
        }
    });
    panel.on_drop_asset_onto_node({
        let context = context.clone();
        let weak = window.as_weak();
        move |asset, node| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let parent = (!node.is_empty()).then_some(node.as_str());
            run_command(&context, &window, |session| {
                session
                    .drop_asset_into_world(asset.as_str(), WorldAssetTarget::Hierarchy { parent })
            });
        }
    });
    viewport.on_drop_asset_onto_viewport({
        let context = context.clone();
        let weak = window.as_weak();
        move |asset, x, y| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let position = context.render().viewport_drop_position(x, y);
            run_command(&context, &window, |session| {
                session
                    .drop_asset_into_world(asset.as_str(), WorldAssetTarget::Viewport { position })
            });
        }
    });
}

#[cfg(test)]
#[path = "../../tests/app/asset_actions/world/mod.rs"]
mod tests;

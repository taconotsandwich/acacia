use acacia_editor::session::EditorRefreshHint;

use crate::MainWindow;

use super::action_context::ActionContext;
use super::surface_sync::sync_hints_surfaces;
use super::viewport_reflect::reflect_world_to_viewport;
use acacia_editor_host::render_coordinator::{
    VIEWPORT_SETTLE_FRAME_REQUESTS, VIEWPORT_SINGLE_FRAME_REQUEST,
};

/// The single repaint seam after an editor state write. Reads a fresh snapshot,
/// updates the hinted panels, and reflects world-affecting edits through the
/// context-owned visible renderer. Shared by `run_command` and the live-control
/// dispatcher, so both entry surfaces produce the same UI and viewport result.
/// The caller must hold no borrow of the context's session.
pub(super) fn apply_refresh(
    window: &MainWindow,
    actions: &ActionContext,
    hints: &[EditorRefreshHint],
) {
    let snapshot = actions.session().borrow().snapshot();
    sync_hints_surfaces(
        window,
        &snapshot,
        hints,
        actions.ui().floating_windows(),
        actions.ui().thumbnails(),
    );
    #[cfg(feature = "editor-package-acacia-graph")]
    super::graph_surface::sync_graph_surface(
        window,
        actions.session(),
        actions.ui().floating_windows(),
        actions.ui().graph_surface(),
    );
    // Mirror the current selection into the viewport so the transform gizmo
    // follows it. Cheap (just the id string); the gizmo reads the world position
    // from the preview world each frame, so this only needs to run on changes.
    let render = actions.render();
    render.set_viewport_tool(&snapshot.active_tool);
    let id = snapshot.selected_node_id.clone();
    render.set_viewport_selection((!id.is_empty()).then_some(id));
    if hints.contains(&EditorRefreshHint::World)
        || hints.contains(&EditorRefreshHint::Inspector)
        || hints.contains(&EditorRefreshHint::Assets)
    {
        let frames = if hints.contains(&EditorRefreshHint::World)
            || hints.contains(&EditorRefreshHint::Assets)
        {
            VIEWPORT_SETTLE_FRAME_REQUESTS
        } else {
            VIEWPORT_SINGLE_FRAME_REQUEST
        };
        render.request_viewport(frames);
        render.invalidate_asset_preview();
        render.request_asset_preview(frames);
        if hints.contains(&EditorRefreshHint::World) {
            render.request_game_view(VIEWPORT_SETTLE_FRAME_REQUESTS);
        }
    }
    if hints.contains(&EditorRefreshHint::World) {
        reflect_world_to_viewport(
            window,
            actions.session(),
            render,
            actions.ui().floating_windows(),
        );
    }
}

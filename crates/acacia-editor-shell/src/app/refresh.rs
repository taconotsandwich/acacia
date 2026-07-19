use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor::service::EditorRefreshHint;

use crate::MainWindow;

use super::app_state::{VIEWPORT_SETTLE_FRAME_REQUESTS, VIEWPORT_SINGLE_FRAME_REQUEST};
use super::request_viewport_frames;
use super::surface_sync::sync_hints_surfaces;
use super::viewport_reflect::reflect_world_to_viewport;
use super::REFLECT;

/// The single read-after-write seam for every editor action. Borrows the host
/// mutably, runs the command against the service, captures its refresh hints,
/// then reads a fresh snapshot — all while holding the borrow. The borrow is
/// dropped before `sync_hints` so the panel sync (and any re-entrant UI work it
/// triggers) never observes the `RefCell` as already-borrowed.
/// Repaint the panels named by `hints` and reflect a world-affecting edit into the
/// live viewport (the v1 phase-gate's "see it update in viewport" leg). Shared by
/// every editor action (`run_command`) and the live-control pump, so a wire edit
/// repaints exactly as a UI action does. The caller must hold no borrow of `host`
/// (this re-borrows it to read a fresh snapshot).
pub(super) fn apply_refresh(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    hints: &[EditorRefreshHint],
) {
    let snapshot = host.borrow().service().snapshot();
    sync_hints_surfaces(window, &snapshot, hints);
    #[cfg(feature = "editor-package-acacia-graph")]
    super::graph_surface::sync_graph_surface(window, host);
    // Mirror the current selection into the viewport so the transform gizmo
    // follows it. Cheap (just the id string); the gizmo reads the world position
    // from the preview world each frame, so this only needs to run on changes.
    REFLECT.with(|cell| {
        if let Some(handles) = cell.borrow().as_ref() {
            let id = snapshot.selected_node_id.clone();
            handles
                .renderer
                .borrow_mut()
                .set_selection((!id.is_empty()).then_some(id));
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
                request_viewport_frames(&handles.viewport_frame_requests, frames);
                *handles.active_asset_preview_key.borrow_mut() = None;
                request_viewport_frames(&handles.asset_preview_frame_requests, frames);
                if hints.contains(&EditorRefreshHint::World) {
                    request_viewport_frames(
                        &handles.game_view_frame_requests,
                        VIEWPORT_SETTLE_FRAME_REQUESTS,
                    );
                }
            }
        }
    });
    if hints.contains(&EditorRefreshHint::World) {
        reflect_world_to_viewport(window, host);
    }
}

use acacia_editor::session::EditorRefreshHint;

use crate::MainWindow;

use super::action_context::ActionContext;
use super::surface_sync::sync_hints_surfaces;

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
    let refresh = actions
        .render()
        .refresh_editor(&mut actions.session().borrow_mut(), hints);
    sync_hints_surfaces(
        window,
        &refresh.snapshot,
        &refresh.hints,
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
}

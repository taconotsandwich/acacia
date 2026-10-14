use acacia_editor::session::{EditorRefreshHint, EditorSession};
use acacia_editor::state::{ConsoleEntry, EditorPanelSnapshot};

use super::{RenderCoordinator, VIEWPORT_SETTLE_FRAME_REQUESTS, VIEWPORT_SINGLE_FRAME_REQUEST};

pub struct EditorRefresh {
    pub snapshot: EditorPanelSnapshot,
    pub hints: Vec<EditorRefreshHint>,
}

impl RenderCoordinator {
    /// Apply command effects before publishing the frontend's next projection.
    /// UI and live API commands both enter here after releasing their session borrow.
    pub fn refresh_editor(
        &self,
        session: &mut EditorSession,
        hints: &[EditorRefreshHint],
    ) -> EditorRefresh {
        #[cfg(feature = "editor-package-acacia-tweening")]
        if hints.iter().any(|hint| {
            matches!(
                hint,
                EditorRefreshHint::World | EditorRefreshHint::Inspector | EditorRefreshHint::Assets
            )
        }) {
            self.end_tween_preview();
        }
        let snapshot = session.snapshot();
        self.set_viewport_tool(&snapshot.active_tool);
        self.set_viewport_selection(
            (!snapshot.selected_node_id.is_empty()).then_some(snapshot.selected_node_id),
        );
        let world_changed = hints.contains(&EditorRefreshHint::World);
        if world_changed
            || hints.contains(&EditorRefreshHint::Inspector)
            || hints.contains(&EditorRefreshHint::Assets)
        {
            let frames = if world_changed || hints.contains(&EditorRefreshHint::Assets) {
                VIEWPORT_SETTLE_FRAME_REQUESTS
            } else {
                VIEWPORT_SINGLE_FRAME_REQUEST
            };
            self.request_viewport(frames);
            self.invalidate_asset_preview();
            self.request_asset_preview(frames);
            if world_changed {
                self.request_game_view(VIEWPORT_SETTLE_FRAME_REQUESTS);
            }
        }
        let mut hints = hints.to_vec();
        if world_changed && let Err(error) = self.reflect_authoring(session) {
            eprintln!("acacia-editor: {error}");
            session.push_console_entry(ConsoleEntry::error(error, "editor"));
            if !hints.contains(&EditorRefreshHint::Console) {
                hints.push(EditorRefreshHint::Console);
            }
        }
        EditorRefresh {
            snapshot: session.snapshot(),
            hints,
        }
    }
}

#[cfg(test)]
#[path = "../tests/refresh.rs"]
mod tests;

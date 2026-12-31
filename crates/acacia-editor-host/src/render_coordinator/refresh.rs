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
    pub fn refresh_editor(&self, session: &mut EditorSession, hints: &[EditorRefreshHint]) -> EditorRefresh {
        let snapshot = session.snapshot();
        let (hints, reported) = self.refresh_views(session, &snapshot, hints);
        EditorRefresh {
            // Only a failure the refresh reports writes to the session.
            snapshot: if reported { session.snapshot() } else { snapshot },
            hints,
        }
    }

    /// [`Self::refresh_editor`] for a caller that holds `snapshot`, which shows
    /// the session as it is. Answers the hints, with what the refresh added.
    pub(crate) fn refresh_from(
        &self,
        session: &mut EditorSession,
        snapshot: &EditorPanelSnapshot,
        hints: &[EditorRefreshHint],
    ) -> Vec<EditorRefreshHint> {
        self.refresh_views(session, snapshot, hints).0
    }

    /// Bring the views in step with `snapshot`. Answers the hints, with what
    /// the refresh added, and whether it reported a failure to the session's
    /// console, which `snapshot` then does not show.
    fn refresh_views(
        &self,
        session: &mut EditorSession,
        snapshot: &EditorPanelSnapshot,
        hints: &[EditorRefreshHint],
    ) -> (Vec<EditorRefreshHint>, bool) {
        if hints.iter().any(|hint| {
            matches!(
                hint,
                EditorRefreshHint::World | EditorRefreshHint::Inspector | EditorRefreshHint::Assets
            )
        }) {
            self.end_frame_preview();
        }
        self.set_viewport_tool(&snapshot.active_tool);
        self.set_viewport_selection(&crate::world_view::view_selection(snapshot));
        let world_changed = hints.contains(&EditorRefreshHint::World);
        if world_changed || hints.contains(&EditorRefreshHint::Inspector) || hints.contains(&EditorRefreshHint::Assets)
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
        let mut reported = false;
        if world_changed && let Err(error) = self.reflect_authoring(session) {
            eprintln!("acacia-editor: {error}");
            session.push_console_entry(ConsoleEntry::error(error.to_string(), "editor"));
            if !hints.contains(&EditorRefreshHint::Console) {
                hints.push(EditorRefreshHint::Console);
            }
            reported = true;
        }
        (hints, reported)
    }
}

#[cfg(test)]
#[path = "../tests/refresh.rs"]
mod tests;

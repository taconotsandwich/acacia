use acacia_editor::session::EditorSession;

use super::VIEWPORT_SETTLE_FRAME_REQUESTS;
use super::{RenderCoordinator, RenderCoordinatorError, ShownWorlds, ViewportPreviewKey, request_frames};
use crate::world_view::WorldView;

impl RenderCoordinator {
    /// Draw the scene and game views over the session's world with the frame
    /// override `show` sets on each, until [`Self::end_frame_preview`]. A
    /// package editor's scene preview, such as a sampled tween, enters here.
    pub fn preview_frame(
        &self,
        session: &EditorSession,
        show: &mut dyn FnMut(&mut dyn WorldView) -> Result<(), RenderCoordinatorError>,
    ) -> Result<(), RenderCoordinatorError> {
        let mut state = self.state_mut();
        let state = &mut *state;
        state.shown = ShownWorlds::default();
        let views = state.views.as_mut().ok_or(RenderCoordinatorError::Unavailable)?;
        request_frames(&mut state.viewport_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
        request_frames(&mut state.game_view_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
        if !state.frame_preview_active {
            let world = session.to_node_file()?;
            views.viewport.reload_world(&world)?;
            views.game_view.reload_runtime_world(&world)?;
            state.active_viewport_preview = Some(ViewportPreviewKey::World);
        }
        show(&mut *views.viewport)?;
        if let Err(error) = show(&mut *views.game_view) {
            views.viewport.clear_frame_override();
            views.game_view.clear_frame_override();
            state.frame_preview_active = false;
            state.timeline_scrub.end();
            return Err(error);
        }
        state.frame_preview_active = true;
        state.timeline_scrub.begin();
        Ok(())
    }

    /// End the frame preview, drawing the authored world again. False when
    /// none was shown.
    pub fn end_frame_preview(&self) -> bool {
        let mut state = self.state_mut();
        if !std::mem::take(&mut state.frame_preview_active) {
            return false;
        }
        if let Some(views) = state.views.as_mut() {
            views.viewport.clear_frame_override();
            views.game_view.clear_frame_override();
        }
        state.timeline_scrub.end();
        request_frames(&mut state.viewport_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
        request_frames(&mut state.game_view_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
        true
    }
}

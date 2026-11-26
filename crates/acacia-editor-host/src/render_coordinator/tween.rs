use acacia_editor::session::EditorSession;
use acacia_tween::TweenClip;

use super::VIEWPORT_SETTLE_FRAME_REQUESTS;
use super::{RenderCoordinator, ViewportPreviewKey, request_frames};
use crate::tween_preview::TweenPreviewBinding;

impl RenderCoordinator {
    /// Show `clip` at `seconds` in the scene and game views, its targets
    /// bound by `bindings`, over the session's world.
    pub fn preview_tween(
        &self,
        session: &EditorSession,
        clip: &TweenClip,
        bindings: &[TweenPreviewBinding],
        seconds: f64,
    ) -> Result<(), String> {
        if !seconds.is_finite() || seconds < 0. {
            return Err("Preview time must be finite and nonnegative".into());
        }
        let mut state = self.state_mut();
        request_frames(&mut state.viewport_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
        request_frames(
            &mut state.game_view_requests,
            VIEWPORT_SETTLE_FRAME_REQUESTS,
        );
        if !state.tween_preview_active {
            let world = session.to_node_file().map_err(|error| error.to_string())?;
            state.viewport.reload_world(&world)?;
            state.game_view.reload_runtime_world(&world)?;
            state.active_viewport_preview = Some(ViewportPreviewKey::World);
        }
        state.viewport.set_tween_preview(clip, bindings, seconds)?;
        if let Err(error) = state.game_view.set_tween_preview(clip, bindings, seconds) {
            state.viewport.clear_tween_preview();
            state.game_view.clear_tween_preview();
            state.tween_preview_active = false;
            state.timeline_scrub.end();
            return Err(error);
        }
        state.tween_preview_active = true;
        state.timeline_scrub.begin();
        Ok(())
    }

    pub fn end_tween_preview(&self) -> bool {
        let mut state = self.state_mut();
        if !std::mem::take(&mut state.tween_preview_active) {
            return false;
        }
        state.viewport.clear_tween_preview();
        state.game_view.clear_tween_preview();
        state.timeline_scrub.end();
        request_frames(&mut state.viewport_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
        request_frames(
            &mut state.game_view_requests,
            VIEWPORT_SETTLE_FRAME_REQUESTS,
        );
        true
    }
}

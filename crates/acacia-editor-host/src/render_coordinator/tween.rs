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
        let state = &mut *state;
        let views = state.views.as_mut().ok_or(super::NO_WORLD_VIEW)?;
        request_frames(&mut state.viewport_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
        request_frames(
            &mut state.game_view_requests,
            VIEWPORT_SETTLE_FRAME_REQUESTS,
        );
        if !state.tween_preview_active {
            let world = session.to_node_file().map_err(|error| error.to_string())?;
            views.viewport.reload_world(&world)?;
            views.game_view.reload_runtime_world(&world)?;
            state.active_viewport_preview = Some(ViewportPreviewKey::World);
        }
        crate::tween_preview::show(&mut *views.viewport, clip, bindings, seconds)?;
        if let Err(error) =
            crate::tween_preview::show(&mut *views.game_view, clip, bindings, seconds)
        {
            views.viewport.clear_frame_override();
            views.game_view.clear_frame_override();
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
        if let Some(views) = state.views.as_mut() {
            views.viewport.clear_frame_override();
            views.game_view.clear_frame_override();
        }
        state.timeline_scrub.end();
        request_frames(&mut state.viewport_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
        request_frames(
            &mut state.game_view_requests,
            VIEWPORT_SETTLE_FRAME_REQUESTS,
        );
        true
    }
}

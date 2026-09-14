use std::time::Instant;

use acacia_editor::dock::controller::DockState;
use acacia_editor::play::PlaySessionState;
use acacia_editor::presentation::play::{
    play_should_step_state, viewport_should_consume_play_snapshot,
};
use acacia_editor::presentation::preview::AssetPreviewSelection;
use acacia_editor::session::EditorSession;
use acacia_profiler::ProfilerSnapshot;
use glam::Vec3;

use super::surfaces::{
    AssetPreviewSurfaceDrive, GameViewSurfaceDrive, VisibleSurfaceDrive, VisibleSurfaceTick,
    WorldViewportSurfaceDrive,
};
use super::RenderCoordinator;
use crate::game_view_metrics::{
    game_view_render_metrics, game_view_render_metrics_with_fallback, ViewportSurfaceMetrics,
};
use crate::viewport_input::ViewportInput;

/// The native frontend reports measured sizes; visibility and render policy
/// come from the shared dock and session.
#[derive(Clone, Copy, Debug)]
pub struct EditorSurfaceMetrics {
    pub world: Option<ViewportSurfaceMetrics>,
    pub asset_preview: Option<ViewportSurfaceMetrics>,
    pub game_view: Option<ViewportSurfaceMetrics>,
    pub scale: f32,
    pub game_view_profile_index: i32,
}

pub struct ProfilerPanelUpdate {
    pub snapshot: ProfilerSnapshot,
    pub follow_live: bool,
    pub enabled: bool,
}

pub struct EditorFrameUpdate {
    pub surfaces: VisibleSurfaceTick,
    pub play_state: PlaySessionState,
    pub profiler: Option<ProfilerPanelUpdate>,
}

impl RenderCoordinator {
    pub fn tick_visible(
        &self,
        session: &mut EditorSession,
        dock: &DockState,
        input: &ViewportInput,
        metrics: EditorSurfaceMetrics,
        now: Instant,
    ) -> EditorFrameUpdate {
        let dt = {
            let mut state = self.state_mut();
            let dt = now.saturating_duration_since(state.last_tick).as_secs_f32();
            state.last_tick = now;
            dt
        };
        let viewport_visible = dock.is_viewport_visible();
        let game_view_visible = dock.is_game_view_visible();
        let profiler_visible = dock.is_profiler_visible();
        let profiler = &session.presentation().profiler;
        let profiler_drives_render = profiler_visible && profiler.enabled && profiler.follow_live;
        let stepping = play_should_step_state(session.play_session_state());
        let fly_dir = input.fly_dir();
        let shared_game_view_surface = game_view_render_metrics_with_fallback(
            metrics.game_view,
            metrics.world,
            metrics.game_view_profile_index,
            metrics.scale,
        );
        let mut step_error = None;
        let live_frame = if stepping && (viewport_visible || game_view_visible) {
            match session.step_play_frame(1, shared_game_view_surface.map(|surface| surface.size()))
            {
                Ok((_, frame)) => Some(frame),
                Err(error) => {
                    step_error = Some(format!("play stopped: {error}"));
                    None
                }
            }
        } else {
            None
        };
        // A failed step may have stopped the child. Rendering must use the
        // resulting session state to restore authoring content this same tick.
        let play_state = session.play_session_state();
        let playing = play_state.is_active();
        let live_snapshot_enabled = viewport_should_consume_play_snapshot(play_state);
        let selection = AssetPreviewSelection::from_snapshot(&session.snapshot());
        let mut surfaces = self.drive_visible_surfaces(VisibleSurfaceDrive {
            world: WorldViewportSurfaceDrive {
                session,
                visible: viewport_visible,
                surface: metrics.world,
                scale: metrics.scale,
                profiler_drives_render,
                camera_flying: viewport_visible && fly_dir != Vec3::ZERO,
                fly_dir,
                dt,
                preview_target: shared_game_view_surface,
                live_frame: live_frame.as_ref(),
                live_snapshot_enabled,
                live_frame_available: live_frame.is_some() && live_snapshot_enabled,
                playing,
            },
            asset_preview: AssetPreviewSurfaceDrive {
                selection: &selection,
                session,
                visible: dock.is_asset_preview_visible(),
                surface: metrics.asset_preview,
                scale: metrics.scale,
                preview_target: shared_game_view_surface,
                playing,
            },
            game_view: GameViewSurfaceDrive {
                session,
                visible: game_view_visible,
                render_surface: game_view_render_metrics(
                    metrics.game_view,
                    metrics.game_view_profile_index,
                    metrics.scale,
                ),
                stepping,
                live_frame: live_frame.as_ref(),
                playing,
            },
        });
        surfaces.play_error = surfaces.play_error.or(step_error);
        let profiler = (profiler_visible && (profiler_drives_render || surfaces.renderer_advanced))
            .then(|| {
                let view = &session.presentation().profiler;
                ProfilerPanelUpdate {
                    snapshot: self.profiler_snapshot(if view.follow_live {
                        None
                    } else {
                        view.selected
                    }),
                    follow_live: view.follow_live,
                    enabled: view.enabled,
                }
            });
        EditorFrameUpdate {
            surfaces,
            play_state,
            profiler,
        }
    }
}

#[cfg(test)]
#[path = "../tests/render_tick.rs"]
mod tests;

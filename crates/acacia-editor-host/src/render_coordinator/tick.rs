use std::time::Instant;

use acacia_editor::dock::controller::DockState;
use acacia_editor::panels::{INSPECTOR, WORLD_HIERARCHY};
use acacia_editor::play::{PlaySessionState, PlayWorldView};
use acacia_editor::presentation::play::{play_should_step_state, viewport_should_consume_play_snapshot};
use acacia_editor::presentation::preview::AssetPreviewSelection;
use acacia_editor::session::{EditorSession, SessionPlayError};
use acacia_editor::state::EditorPanelSnapshot;
use acacia_profiler::ProfilerSnapshot;
use glam::Vec3;

use super::RenderCoordinator;
use super::surfaces::{
    AssetPreviewSurfaceDrive, GameViewSurfaceDrive, VisibleSurfaceDrive, VisibleSurfaceTick, WorldViewportSurfaceDrive,
};
use crate::game_view_metrics::{RenderBufferMetrics, game_view_surface_metrics};
use crate::viewport_input::ViewportInput;

/// The native frontend reports measured sizes; visibility and render policy
/// come from the shared dock and session.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EditorSurfaceMetrics {
    pub world: Option<RenderBufferMetrics>,
    pub asset_preview: Option<RenderBufferMetrics>,
    pub game_view: Option<RenderBufferMetrics>,
}

#[derive(Clone, Debug)]
pub struct ProfilerPanelUpdate {
    pub snapshot: ProfilerSnapshot,
    pub target: acacia_profiler::ProfilerTarget,
    pub config: acacia_profiler::ProfilerConfig,
    pub follow_live: bool,
    pub enabled: bool,
    pub counters: Vec<crate::profiler_metrics_projection::CounterRow>,
    pub gauges: Vec<crate::profiler_metrics_projection::GaugeRow>,
    pub target_note: Option<String>,
}

impl Default for ProfilerPanelUpdate {
    fn default() -> Self {
        Self {
            snapshot: ProfilerSnapshot {
                target: acacia_profiler::ProfilerTarget::EditorViewport,
                summaries: Vec::new(),
                selected_frame: None,
            },
            target: acacia_profiler::ProfilerTarget::EditorViewport,
            config: acacia_profiler::ProfilerConfig::default(),
            follow_live: true,
            enabled: false,
            counters: Vec::new(),
            gauges: Vec::new(),
            target_note: None,
        }
    }
}

pub struct EditorFrameUpdate {
    pub surfaces: VisibleSurfaceTick,
    pub play_state: PlaySessionState,
    pub profiler: Option<ProfilerPanelUpdate>,
    /// The running world the session holds changed without a step, for a
    /// panel that came to show it.
    pub play_world_changed: bool,
    pub play_input_changed: bool,
}

impl RenderCoordinator {
    /// Advance the visible surfaces once. `published` is the snapshot the
    /// session last published; the surfaces read the asset selection from it
    /// instead of building a snapshot of their own.
    pub fn tick_visible(
        &self,
        session: &mut EditorSession,
        published: &EditorPanelSnapshot,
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
        session.advance_console_frame();
        let viewport_visible = dock.is_viewport_visible();
        let game_view_visible = dock.is_game_view_visible();
        let profiler_visible = dock.is_profiler_visible();
        let input_visible = dock.is_panel_visible(acacia_editor::panels::INPUT_DEBUGGER);
        session.set_play_input_view(input_visible);
        session.sync_profiler_target_with_play();
        let active_target = session.presentation().profiler.target;
        // The engine's profiler config is the one record of whether frames are
        // captured; a profiler that records nothing has none to follow, and a
        // hidden scene view draws no frames worth following.
        let viewport_config = self.profiler_config();
        let profiling = viewport_config.enabled;
        let profiler_drives_render = viewport_visible
            && profiler_visible
            && active_target == acacia_profiler::ProfilerTarget::EditorViewport
            && profiling
            && session.presentation().profiler.follow_live;
        let stepping = play_should_step_state(session.play_session_state());
        let fly_dir = input.fly_dir();
        let shared_game_view_surface =
            game_view_surface_metrics(metrics.game_view, metrics.world, session.game_view_size());
        let mut step_error = None;
        let mut play_world_changed = false;
        session.set_play_world_view(play_world_view(published, dock));
        // A game on a loop of its own runs whether or not a view draws it,
        // and only a poll brings what it logs and the error it stops on to
        // the Console.
        if stepping && (viewport_visible || game_view_visible || input_visible || session.play_has_own_loop()) {
            let current = session.play_viewport();
            let viewport = shared_game_view_surface.map(|surface| surface.play_viewport(current));
            if let Err(error) = session.step_play_at(1, viewport) {
                step_error = Some(step_failure(session, &error));
            }
        } else {
            if session.play_session_state().is_paused()
                && let Some(surface) = shared_game_view_surface
            {
                let viewport = surface.play_viewport(session.play_viewport());
                if let Err(error) = session.set_play_viewport(viewport) {
                    step_error = Some(error.to_string());
                }
            }
            match session.sync_play_world() {
                Ok(changed) => play_world_changed = changed,
                Err(error) => step_error = Some(error.to_string()),
            }
        }
        let play_input_changed = session.sync_play_input();
        let live_frame = session.play_live_frame();
        // A failed step may have stopped the child. Rendering must use the
        // resulting session state to restore authoring content this same tick.
        let play_state = session.play_session_state();
        let playing = play_state.is_active();
        let live_snapshot_enabled = viewport_should_consume_play_snapshot(play_state);
        let selection = AssetPreviewSelection::from_snapshot(published);
        let mut surfaces = self.drive_visible_surfaces(VisibleSurfaceDrive {
            world: WorldViewportSurfaceDrive {
                session,
                published,
                visible: viewport_visible,
                surface: metrics.world.map(|m| m.surface),
                scale: metrics.world.map_or(1.0, |m| m.scale_factor as f32),
                profiler_drives_render,
                camera_flying: viewport_visible && fly_dir != Vec3::ZERO,
                fly_dir,
                dt,
                preview_target: shared_game_view_surface,
                live_frame: live_frame.as_ref(),
                live_snapshot_enabled,
                playing,
            },
            asset_preview: AssetPreviewSurfaceDrive {
                selection: &selection,
                published,
                session,
                visible: dock.is_asset_preview_visible(),
                surface: metrics.asset_preview.map(|m| m.surface),
                scale: metrics.asset_preview.map_or(1.0, |m| m.scale_factor as f32),
                preview_target: shared_game_view_surface,
                playing,
            },
            game_view: GameViewSurfaceDrive {
                session,
                visible: game_view_visible,
                render_surface: game_view_surface_metrics(metrics.game_view, None, session.game_view_size()),
                playing,
            },
        });
        surfaces.play_error = surfaces.play_error.or(step_error);
        for diagnostic in self.take_render_pipeline_diagnostics() {
            session.push_console_entry(acacia_editor::state::ConsoleEntry::warn(diagnostic, "rendering"));
        }
        session.sync_profiler_target_with_play();
        let profiler = profiler_visible.then(|| {
            let (target, selected, follow_live, view_gpu, view_detail) = {
                let view = &session.presentation().profiler;
                (
                    view.target,
                    if view.follow_live { None } else { view.selected },
                    view.follow_live,
                    view.gpu_profiling,
                    view.detail_level,
                )
            };
            match target {
                acacia_profiler::ProfilerTarget::EditorViewport => {
                    let snapshot = self.profiler_snapshot(selected);
                    let (counters, gauges) = crate::profiler_metrics_projection::extract_counters_and_gauges(
                        snapshot.selected_frame.as_ref(),
                    );
                    ProfilerPanelUpdate {
                        snapshot,
                        target,
                        config: viewport_config.clone(),
                        follow_live,
                        enabled: viewport_config.enabled,
                        counters,
                        gauges,
                        target_note: None,
                    }
                }
                acacia_profiler::ProfilerTarget::PlayMode | acacia_profiler::ProfilerTarget::Remote => {
                    match session.tick_inspected_profiler(target, selected) {
                        Ok((config, snapshot)) => {
                            let (counters, gauges) = crate::profiler_metrics_projection::extract_counters_and_gauges(
                                snapshot.selected_frame.as_ref(),
                            );
                            ProfilerPanelUpdate {
                                snapshot,
                                enabled: config.enabled,
                                config,
                                target,
                                follow_live,
                                counters,
                                gauges,
                                target_note: None,
                            }
                        }
                        Err(note) => ProfilerPanelUpdate {
                            snapshot: ProfilerSnapshot {
                                target,
                                summaries: Vec::new(),
                                selected_frame: None,
                            },
                            target,
                            config: acacia_profiler::ProfilerConfig {
                                enabled: false,
                                detail_level: view_detail,
                                gpu_profiling: view_gpu,
                                ring_buffer_capacity: viewport_config.ring_buffer_capacity,
                            },
                            follow_live,
                            enabled: false,
                            counters: Vec::new(),
                            gauges: Vec::new(),
                            target_note: Some(note.to_string()),
                        },
                    }
                }
            }
        });
        EditorFrameUpdate {
            surfaces,
            play_state,
            profiler,
            play_world_changed,
            play_input_changed,
        }
    }
}

/// What the Console says of a step that failed. Play goes on when a game that
/// is not essential ends, so the text names that game, and says that Play
/// stopped only when it did.
fn step_failure(session: &EditorSession, error: &SessionPlayError) -> String {
    if !session.play_session_state().can_toggle_pause() {
        return format!("play stopped: {error}");
    }
    let SessionPlayError::InstancesFailed(failures) = error else {
        return error.to_string();
    };
    let games = session.play_instances();
    failures
        .iter()
        .map(|failure| {
            let runs = games
                .iter()
                .any(|game| game.name == failure.name && game.state.can_toggle_pause());
            if runs {
                failure.to_string()
            } else {
                format!("'{}' ended, play goes on: {}", failure.name, failure.source)
            }
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// What the panels shown read of the running world: the Hierarchy its tree,
/// the Inspector the node it targets, and the scene view its transforms and
/// UI canvases. The Game View shows the frames the session draws, and reads
/// nothing of the world.
fn play_world_view(published: &EditorPanelSnapshot, dock: &DockState) -> Option<PlayWorldView> {
    let draws_world = dock.is_viewport_visible();
    let inspect = (dock.is_panel_visible(INSPECTOR) && published.inspector_target_type == "node")
        .then(|| uuid::Uuid::parse_str(&published.inspector_target_id).ok())
        .flatten();
    (draws_world || inspect.is_some() || dock.is_panel_visible(WORLD_HIERARCHY)).then_some(PlayWorldView {
        inspect,
        ui_canvases: draws_world,
    })
}

#[cfg(test)]
#[path = "../tests/render_tick.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/render_tick_play_world.rs"]
mod play_world_tests;

#[cfg(test)]
#[path = "../tests/render_tick_gizmos.rs"]
mod gizmo_tests;

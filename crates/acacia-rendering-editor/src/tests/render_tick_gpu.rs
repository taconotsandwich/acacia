use crate::play_tick_workload::render_showing_game_view;
use crate::viewport::gpu_ready_or_skip;
use acacia_editor::dock::controller::DockState;
use acacia_editor::panels::GAME_VIEW;
use acacia_editor::presentation::GameViewSize;
use acacia_editor::session::EditorSession;
use acacia_editor_host::game_view_metrics::RenderBufferMetrics;
use acacia_editor_host::render_coordinator::RenderCoordinator;
use acacia_editor_host::render_coordinator::tick::{EditorFrameUpdate, EditorSurfaceMetrics};
use acacia_editor_host::viewport_input::ViewportInput;
use std::time::Instant;

#[path = "game_view_child.rs"]
mod child_sizes;

fn metrics() -> EditorSurfaceMetrics {
    EditorSurfaceMetrics {
        world: None,
        asset_preview: None,
        game_view: None,
    }
}

/// One tick with the Game View at the size the frontend last reported for
/// it, or before it reported any.
fn tick_game_view(
    render: &RenderCoordinator,
    session: &mut EditorSession,
    dock: &DockState,
    game_view: Option<RenderBufferMetrics>,
) -> EditorFrameUpdate {
    assert!(dock.is_game_view_visible());
    let published = session.publish_snapshot();
    render.tick_visible(
        session,
        &published,
        dock,
        &ViewportInput::default(),
        EditorSurfaceMetrics {
            game_view,
            ..metrics()
        },
        Instant::now(),
    )
}

#[test]
fn game_view_sizes_resize_the_compiled_child_and_scale_keeps_its_present_target() {
    let (render, _, setup, ()) = render_showing_game_view(|_, _, _| ());
    if gpu_ready_or_skip(setup.game_view_ready) {
        child_sizes::resizes(&render);
    }
    render.shutdown();
}

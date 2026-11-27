use crate::play_tick_workload::render_showing_game_view;
use crate::viewport::gpu_ready_or_skip;
use acacia_editor::dock::controller::DockState;
use acacia_editor::panels::GAME_VIEW;
use acacia_editor::presentation::GameViewSize;
use acacia_editor::session::EditorSession;
use acacia_editor::test_play_backend::{Backend, session};
use acacia_editor_host::game_view_metrics::RenderBufferMetrics;
use acacia_editor_host::render_coordinator::tick::{EditorFrameUpdate, EditorSurfaceMetrics};
use acacia_editor_host::render_coordinator::{RenderCoordinator, VIEWPORT_SETTLE_FRAME_REQUESTS};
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

#[cfg(feature = "rendering3d")]
#[test]
fn game_view_sizes_resize_the_compiled_child_and_scale_keeps_its_present_target() {
    let (render, _, setup, ()) = render_showing_game_view(|_, _, _| ());
    if gpu_ready_or_skip(setup.game_view_ready) {
        child_sizes::resizes(&render);
    }
    render.shutdown();
}

#[cfg(feature = "rendering3d")]
#[test]
fn a_drawn_game_view_reaches_the_frontend_without_a_readback() {
    let (render, _, setup, observed) =
        render_showing_game_view(|_, _, game| game.observe(|view| view.debug_stats()));
    if !gpu_ready_or_skip(setup.game_view_ready) {
        return;
    }
    let mut session = session(Backend::default());
    render.request_game_view(VIEWPORT_SETTLE_FRAME_REQUESTS);
    let mut dock = DockState::new();
    dock.select_panel(GAME_VIEW);
    let size = Some(RenderBufferMetrics::new(32, 16, 1.0));
    let shown = (0..=VIEWPORT_SETTLE_FRAME_REQUESTS)
        .filter(|_| {
            tick_game_view(&render, &mut session, &dock, size)
                .surfaces
                .game_view_frame
                .is_some()
        })
        .count();
    let stats = observed.borrow();
    assert_eq!(
        (stats.readback_pending, stats.completed_readbacks),
        (false, 0),
        "the Game View read its frames back"
    );
    assert!(shown > 0, "the Game View showed no frame");
    render.shutdown();
}

#[cfg(feature = "rendering3d")]
#[test]
fn a_frame_skipped_while_every_texture_is_in_use_is_drawn_on_the_next_tick() {
    let (render, published, setup, ()) = render_showing_game_view(|_, _, _| ());
    if !gpu_ready_or_skip(setup.game_view_ready) {
        return;
    }
    let gpu = crate::viewport_world::shared_test_gpu().expect("the renderers run on a GPU");
    let mut session = session(Backend::default());
    let mut dock = DockState::new();
    dock.select_panel(GAME_VIEW);
    let size = Some(RenderBufferMetrics::new(32, 16, 1.0));
    for _ in 0..=VIEWPORT_SETTLE_FRAME_REQUESTS {
        tick_game_view(&render, &mut session, &dock, size);
    }
    // The UI holds every frame it is handed and has not drawn one yet.
    let mut sampled = None;
    for _ in 0..acacia_gpu::MAX_TEXTURE_EXCHANGE_SLOTS {
        render.request_game_view(
            acacia_editor_host::render_coordinator::VIEWPORT_SINGLE_FRAME_REQUEST,
        );
        assert!(
            tick_game_view(&render, &mut session, &dock, size)
                .surfaces
                .game_view_frame
                .is_some(),
            "a requested frame is drawn while a texture is free"
        );
        let frames = published
            .consumer()
            .expect("the Game View published its frames");
        let shown = frames.latest().expect("the drawn frame is shown");
        sampled = Some((frames, shown));
    }
    let (frames, last) = sampled.expect("frames were sampled");

    render.request_game_view(acacia_editor_host::render_coordinator::VIEWPORT_SINGLE_FRAME_REQUEST);
    let skipped = tick_game_view(&render, &mut session, &dock, size);
    assert!(
        skipped.surfaces.game_view_frame.is_none(),
        "a frame was drawn into a texture the UI samples"
    );
    let drawn = gpu
        .poll_wait()
        .expect("wait for the device")
        .latest_completed
        .expect("the UI's frames completed");
    frames.mark_sampled(last.generation, drawn);

    let next = tick_game_view(&render, &mut session, &dock, size);
    assert!(
        next.surfaces.game_view_frame.is_some(),
        "the skipped frame was drawn once a texture was free"
    );
    render.shutdown();
}

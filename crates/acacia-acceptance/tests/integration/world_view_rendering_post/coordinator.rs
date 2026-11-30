use acacia_editor::dock::controller::DockState;
use acacia_editor::panels::ASSET_PREVIEW;
use acacia_editor::session::EditorSession;
use acacia_editor::test_play_backend::{Backend, session};
use acacia_editor_host::game_view_metrics::RenderBufferMetrics;
use acacia_editor_host::render_coordinator::{
    RenderCoordinator,
    tick::{EditorFrameUpdate, EditorSurfaceMetrics},
};
use acacia_editor_host::viewport_input::ViewportInput;
use acacia_editor_host::world_view::WorldView;
use acacia_post::{TemporalAaConfig, TemporalAaFeature};
use acacia_render::{RenderPipeline, ViewHistoryStore};
use acacia_rendering_editor::play_tick_workload::render_showing_game_view;
use acacia_rendering_editor::viewport::gpu_ready_or_skip;
use std::time::Instant;

#[test]
fn the_visible_scene_view_renders_to_convergence_then_idles() {
    crate::initialize_editor_registry();
    let (render, _, setup, (probe, history)) = render_showing_game_view(|view, _, _| {
        let probe = view.probe();
        let history = view.observe(|view| {
            view.world()
                .and_then(|world| world.get_resource::<ViewHistoryStore>())
                .map(|history| history.needs_more_frames())
        });
        (probe, history)
    });
    if !gpu_ready_or_skip(setup.viewport_ready) {
        render.shutdown();
        return;
    }
    render.set_viewport_view_mode(acacia_editor_host::viewport_contract::ViewportViewMode::D3);
    let mut session = session(Backend::default());
    let mut dock = DockState::new();
    measure_viewport(&render, &mut session, &dock);
    probe.with_viewport(&render, |view| {
        assert!(
            view.world_mut()
                .expect("the rendering World View keeps a world")
                .resource_mut::<RenderPipeline>()
                .remove_feature("acacia::temporal_aa")
        );
        acacia_render::config::insert_feature_in_canonical_order(
            view.world_mut()
                .expect("the rendering World View keeps a world")
                .resource_mut::<RenderPipeline>(),
            Box::new(TemporalAaFeature::with_config(TemporalAaConfig {
                current_frame_weight: 0.25,
                ..Default::default()
            })),
        );
    });
    for _ in 0..9 {
        assert!(
            tick(&render, &mut session, &dock)
                .surfaces
                .renderer_advanced,
            "pending temporal work outlives the fixed request budget"
        );
    }
    for _ in 0..64 {
        tick(&render, &mut session, &dock);
    }
    assert!(
        !tick(&render, &mut session, &dock)
            .surfaces
            .renderer_advanced
    );
    assert!(
        !history
            .borrow()
            .expect("the rendering World View keeps a history")
    );
    probe.with_viewport(&render, |view| {
        view.world()
            .expect("the rendering World View keeps a world")
            .resource::<ViewHistoryStore>()
            .invalidate_convergence();
    });
    dock.select_panel(ASSET_PREVIEW);
    assert!(
        !tick(&render, &mut session, &dock)
            .surfaces
            .renderer_advanced,
        "a hidden view cannot spin on temporal demand"
    );
    dock.select_panel(acacia_editor::panels::VIEWPORT);
    assert!(
        tick(&render, &mut session, &dock)
            .surfaces
            .renderer_advanced
    );
    probe.with_viewport(&render, |view| {
        view.apply_device_loss(true);
    });
    assert!(
        !tick(&render, &mut session, &dock)
            .surfaces
            .renderer_advanced,
        "an unavailable view cannot spin on temporal demand"
    );
    render.shutdown();
}

fn metrics() -> EditorSurfaceMetrics {
    EditorSurfaceMetrics {
        world: None,
        asset_preview: None,
        game_view: None,
    }
}

/// One tick against the snapshot the session publishes just before it, as
/// the session thread's ticks are.
fn tick(
    render: &RenderCoordinator,
    session: &mut EditorSession,
    dock: &DockState,
) -> EditorFrameUpdate {
    let published = session.publish_snapshot();
    render.tick_visible(
        session,
        &published,
        dock,
        &ViewportInput::default(),
        metrics(),
        Instant::now(),
    )
}

/// One tick with the Viewport shown at a size the frontend measured.
fn measure_viewport(render: &RenderCoordinator, session: &mut EditorSession, dock: &DockState) {
    assert!(dock.is_viewport_visible());
    let published = session.publish_snapshot();
    render.tick_visible(
        session,
        &published,
        dock,
        &ViewportInput::default(),
        EditorSurfaceMetrics {
            world: Some(RenderBufferMetrics::new(64, 64, 1.0)),
            ..metrics()
        },
        Instant::now(),
    );
}

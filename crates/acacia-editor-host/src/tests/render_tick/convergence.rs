use super::*;
use acacia_post::{TemporalAaConfig, TemporalAaFeature};
use acacia_render::{RenderPipeline, ViewHistoryStore};

#[test]
fn the_visible_scene_view_renders_to_convergence_then_idles() {
    let render = render();
    if !crate::viewport::gpu_ready_or_skip(render.test_views().viewport.gpu_ready()) {
        render.shutdown();
        return;
    }
    render.set_viewport_view_mode(crate::viewport_contract::ViewportViewMode::D3);
    let mut session = session(Backend::default());
    let mut dock = DockState::new();
    measure_viewport(&render, &mut session, &dock);
    {
        let mut views = render.test_views_mut();
        assert!(
            views
                .viewport
                .world_mut()
                .expect("the rendering World View keeps a world")
                .resource_mut::<RenderPipeline>()
                .remove_feature("acacia::temporal_aa")
        );
        acacia_render::config::insert_feature_in_canonical_order(
            views
                .viewport
                .world_mut()
                .expect("the rendering World View keeps a world")
                .resource_mut::<RenderPipeline>(),
            Box::new(TemporalAaFeature::with_config(TemporalAaConfig {
                current_frame_weight: 0.25,
                ..Default::default()
            })),
        );
    }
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
        !render
            .test_views()
            .viewport
            .world()
            .expect("the rendering World View keeps a world")
            .resource::<ViewHistoryStore>()
            .needs_more_frames()
    );
    render
        .test_views()
        .viewport
        .world()
        .expect("the rendering World View keeps a world")
        .resource::<ViewHistoryStore>()
        .invalidate_convergence();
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
    render.test_views_mut().viewport.apply_device_loss(true);
    assert!(
        !tick(&render, &mut session, &dock)
            .surfaces
            .renderer_advanced,
        "an unavailable view cannot spin on temporal demand"
    );
    render.shutdown();
}

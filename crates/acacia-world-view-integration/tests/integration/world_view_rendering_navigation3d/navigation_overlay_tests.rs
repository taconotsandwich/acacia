use acacia_ecs::Phase;
use acacia_navigation::debug::{NavDebugConfig, NavDebugFlags};
use acacia_navigation3d::NavigationWorld3D;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::test_support::navigation_overlay_tests::CapturedNavigationQueue;
use acacia_rendering_editor::viewport::test_support::navigation_overlay_tests::capture_navigation_queue;
use acacia_rendering_editor::viewport::test_support::navigation_overlay_tests::render_ready;
use acacia_rendering_editor::viewport::test_support::navigation_overlay_tests::square_nav_mesh;

#[test]
fn navigation_overlay_rasterizes_loaded_debug_mesh() {
    crate::initialize_editor_registry();
    let Some(gpu) = acacia_rendering_editor::viewport_world::shared_test_gpu() else {
        return;
    };
    let mut renderer = ViewportRenderer::new_with_gpu(256, 256, gpu);

    let baseline = render_ready(&mut renderer);
    renderer.app.add_resource(CapturedNavigationQueue::default());
    renderer.app.schedule.add_system_to_set(
        Phase::PreRender,
        "CaptureNavigationOverlayQueue",
        capture_navigation_queue,
    );
    renderer.app.schedule.configure_set_order(
        Phase::PreRender,
        "NavigationEditorOverlay",
        "CaptureNavigationOverlayQueue",
    );
    acacia_navigation3d::engine::load_nav_mesh(
        &mut renderer.app.world.resource_mut::<NavigationWorld3D>(),
        acacia_navigation::agent_type::NavAgentTypeId::new(0),
        square_nav_mesh(),
    );
    {
        let mut config = renderer.app.world.resource_mut::<NavDebugConfig>();
        config.flags = NavDebugFlags::WALKABLE_POLYGONS | NavDebugFlags::POLYGON_EDGES;
        config.area_colors[0] = [1.0, 0.0, 0.0, 1.0];
        config.overlay_alpha = 1.0;
    }
    renderer.set_navigation_overlay_visible(true);

    let overlay = render_ready(&mut renderer);
    let debug = renderer
        .app
        .world
        .resource::<acacia_navigation::debug::NavDebugDrawBuffer>();
    assert_eq!(debug.triangles.len(), 2);
    assert_eq!(debug.lines.len(), 4);
    let captured = renderer.app.world.resource::<CapturedNavigationQueue>();
    assert_eq!(captured.triangles, 2);
    assert_eq!(captured.lines, 4);
    let graph = renderer.app.world.resource::<acacia_render::engine::RhiRenderGraph>();
    let pass_names = acacia_render::debug::pass_names(&graph);
    assert!(
        pass_names.contains(&"immediate_depth"),
        "viewport graph should contain immediate depth pass: {pass_names:?}"
    );
    let changed_pixels = baseline
        .as_chunks::<4>()
        .0
        .iter()
        .zip(overlay.as_chunks::<4>().0)
        .filter(|(before, after)| before != after)
        .count();

    assert!(
        changed_pixels > 128,
        "navigation overlay should change a visible region, changed {changed_pixels} pixels"
    );
}

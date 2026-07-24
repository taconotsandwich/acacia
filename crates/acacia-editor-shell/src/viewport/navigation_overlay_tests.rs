use std::time::Duration;

use acacia_ecs::{Phase, Res, ResMut, Resource};
use acacia_navigation::{
    NavBvh, NavDebugConfig, NavDebugFlags, NavMesh, NavMeshPolygon, NavigationWorld,
};
use acacia_render::ImmediateDrawQueue;
use glam::Vec3;

use super::*;

#[derive(Default)]
struct CapturedNavigationQueue {
    lines: usize,
    triangles: usize,
}

impl Resource for CapturedNavigationQueue {}

fn capture_navigation_queue(
    queue: Res<ImmediateDrawQueue>,
    mut captured: ResMut<CapturedNavigationQueue>,
) {
    captured.lines = queue.line_count();
    captured.triangles = queue.triangle_count();
}

fn square_navmesh() -> NavMesh {
    let vertices = vec![
        Vec3::new(-0.75, 0.0, -0.75),
        Vec3::new(0.75, 0.0, -0.75),
        Vec3::new(0.75, 0.0, 0.75),
        Vec3::new(-0.75, 0.0, 0.75),
    ];
    let mut indices = [NavMeshPolygon::SENTINEL; 6];
    indices[..4].copy_from_slice(&[0, 1, 2, 3]);
    let polygons = vec![NavMeshPolygon {
        vertex_indices: indices,
        neighbors: [NavMeshPolygon::SENTINEL; 6],
        vertex_count: 4,
        area: 0,
    }];
    let bvh = NavBvh::build(&polygons, &vertices);
    let mut mesh = NavMesh::new(0);
    mesh.set_for_test(vertices, polygons, vec![0], bvh);
    mesh
}

fn render_ready(renderer: &mut ViewportRenderer) -> Vec<u8> {
    let fallback = renderer.render();
    renderer
        .wait_for_pending_readback(Duration::from_secs(2))
        .unwrap_or(fallback)
}

#[test]
fn navigation_overlay_state_defaults_off_and_updates_resource() {
    let mut renderer = ViewportRenderer::new(64, 64);

    assert!(!renderer.navigation_overlay_visible());
    assert!(!renderer.app.world.resource::<NavDebugConfig>().enabled);

    renderer.set_navigation_overlay_visible(true);

    assert!(renderer.navigation_overlay_visible());
    assert!(renderer.app.world.resource::<NavDebugConfig>().enabled);
}

#[test]
fn navigation_overlay_is_suppressed_outside_editor_3d_surface() {
    let mut renderer = ViewportRenderer::new(64, 64);
    renderer.set_navigation_overlay_visible(true);

    renderer.sync_navigation_overlay_state(RenderSurface::Runtime);
    assert!(!renderer.app.world.resource::<NavDebugConfig>().enabled);
    assert!(renderer.navigation_overlay_visible());

    renderer.sync_navigation_overlay_state(RenderSurface::Editor);
    assert!(renderer.app.world.resource::<NavDebugConfig>().enabled);

    renderer.set_view_mode(ViewportViewMode::D2);
    assert!(!renderer.app.world.resource::<NavDebugConfig>().enabled);
    assert!(renderer.navigation_overlay_visible());
}

#[test]
fn navigation_overlay_rasterizes_loaded_debug_mesh() {
    let Ok(gpu) = crate::viewport_world::app::create_editor_gpu() else {
        eprintln!("skipping navigation overlay render test: no GPU adapter available");
        return;
    };
    let mut renderer = ViewportRenderer::new_with_gpu(256, 256, gpu);

    let baseline = render_ready(&mut renderer);
    renderer
        .app
        .add_resource(CapturedNavigationQueue::default());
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
    renderer
        .app
        .world
        .resource_mut::<NavigationWorld>()
        .load_navmesh(0, square_navmesh());
    {
        let config = renderer.app.world.resource_mut::<NavDebugConfig>();
        config.flags = NavDebugFlags::WALKABLE_POLYGONS | NavDebugFlags::POLYGON_EDGES;
        config.area_colors[0] = [1.0, 0.0, 0.0, 1.0];
        config.overlay_alpha = 1.0;
    }
    renderer.set_navigation_overlay_visible(true);

    let overlay = render_ready(&mut renderer);
    let debug = renderer
        .app
        .world
        .resource::<acacia_navigation::NavDebugDrawBuffer>();
    assert_eq!(debug.triangles.len(), 2);
    assert_eq!(debug.lines.len(), 4);
    let captured = renderer.app.world.resource::<CapturedNavigationQueue>();
    assert_eq!(captured.triangles, 2);
    assert_eq!(captured.lines, 4);
    let pass_names = acacia_render::debug::pass_names(
        renderer.app.world.resource::<acacia_render::RenderGraph>(),
    );
    assert!(
        pass_names.contains(&"immediate_depth"),
        "viewport graph should contain immediate depth pass: {pass_names:?}"
    );
    let changed_pixels = baseline
        .chunks_exact(4)
        .zip(overlay.chunks_exact(4))
        .filter(|(before, after)| before != after)
        .count();

    assert!(
        changed_pixels > 128,
        "navigation overlay should change a visible region, changed {changed_pixels} pixels"
    );
}

use acacia_core::engine::ToGlam;
use acacia_core::{GizmoTool, Vector3};
use acacia_editor_test_support::rendering2d_fixtures::loaded_sprite_2d;
use acacia_gizmos::{GizmoAxis, Gizmos2D};
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::gizmo2d::EDITOR_GIZMO_2D_ROTATE_RADIUS_PX;
use acacia_rendering_editor::viewport::test_support::gizmo::identity_transform;
use acacia_rendering_editor::viewport::test_support::runtime_ui::spawn_sprite_node;
use glam::Vec2;

/// The 2D view draws the gizmo through the 2D editor camera, so grabbing and
/// dragging it has to go through that camera too: a click on the drawn X or
/// Y handle grabs it, and a drag moves the node by the world distance the
/// cursor covers along the grabbed axis.
#[cfg(feature = "acacia-rendering2d")]
#[test]
fn editor_2d_gizmo_hit_tests_and_drags_with_the_2d_camera() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(256, 256);
    let renderer =
        acacia_render2d::engine::sprite_renderer_from_handle(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)));
    spawn_sprite_node(&mut r, "sprite", Vec2::ZERO, renderer);
    r.set_selection(&["sprite".to_string()]);
    r.configure_editor_camera_2d();
    let rect = r
        .editor_2d_view_rect()
        .expect("a selected sprite puts the scene view in 2D");

    // Where the 2D overlay draws the gizmo origin and its handles.
    let origin_x = f64::from((0.0 - rect.min().x) / rect.width() * r.width as f32);
    let origin_y = f64::from(rect.max().y / rect.height() * r.height as f32);
    let x_handle = (origin_x + 30.0, origin_y);
    let y_handle = (origin_x, origin_y - 30.0);
    assert_eq!(
        r.gizmo_axis_at(x_handle.0, x_handle.1),
        GizmoAxis::X,
        "a click on the drawn X handle grabs X"
    );
    assert_eq!(
        r.gizmo_axis_at(y_handle.0, y_handle.1),
        GizmoAxis::Y,
        "a click on the drawn Y handle grabs Y"
    );

    r.set_gizmo_tool(GizmoTool::Move);
    assert!(r.try_begin_gizmo_drag(x_handle.0, x_handle.1, identity_transform()));
    let moved = r
        .gizmo_drag_to(x_handle.0 + 40.0, x_handle.1 + 17.0)
        .expect("a drag is live");
    let world_per_pixel = rect.width() / r.width as f32;
    assert!(
        (moved.position.x - 40.0 * world_per_pixel).abs() < 1e-4,
        "a 40 px drag along X moves the node {} world units, got {}",
        40.0 * world_per_pixel,
        moved.position.x
    );
    assert_eq!(moved.position.y, 0.0, "an X drag never moves Y");
    assert_eq!(moved.position.z, 0.0, "an X drag never moves Z");
}

/// The rotate tool draws a ring around the node in the 2D view, the handle a
/// flat view turns a node about Z with: a press on the ring grabs Z, and a
/// drag around it turns the node by the angle the cursor sweeps.
#[cfg(feature = "acacia-rendering2d")]
#[test]
fn editor_2d_rotate_tool_draws_and_drags_a_ring_about_z() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(256, 256);
    let renderer =
        acacia_render2d::engine::sprite_renderer_from_handle(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)));
    spawn_sprite_node(&mut r, "sprite", Vec2::ZERO, renderer);
    r.set_selection(&["sprite".to_string()]);
    r.configure_editor_camera_2d();
    r.set_gizmo_tool(GizmoTool::Rotate);
    let rect = r
        .editor_2d_view_rect()
        .expect("a selected sprite puts the scene view in 2D");
    let origin_x = f64::from((0.0 - rect.min().x) / rect.width() * r.width as f32);
    let origin_y = f64::from(rect.max().y / rect.height() * r.height as f32);
    // A point on the ring half way between where the X and Y arrows point.
    let reach = f64::from(EDITOR_GIZMO_2D_ROTATE_RADIUS_PX) / std::f64::consts::SQRT_2;
    let on_ring = (origin_x + reach, origin_y - reach);

    r.update_gizmo();
    let mut batch = acacia_gizmos::GizmoPrimitiveBatch::default();
    acacia_gizmos::engine::collect_gizmos_2d(
        &r.app.world.resource::<Gizmos2D>(),
        &acacia_gizmos::GizmoConfigStore::new(),
        &mut batch,
    );
    assert!(!batch.segments.is_empty(), "the rotate tool emits GPU ring segments");

    let mut headless = ViewportRenderer::new_without_gpu(256, 256);
    let h_renderer =
        acacia_render2d::engine::sprite_renderer_from_handle(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)));
    spawn_sprite_node(&mut headless, "sprite", Vec2::ZERO, h_renderer);
    headless.set_selection(&["sprite".to_string()]);
    headless.configure_editor_camera_2d();
    headless.set_gizmo_tool(GizmoTool::Rotate);
    let drawn = headless.presentable_frame();
    headless.set_gizmo_visible(false);
    let bare = headless.presentable_frame();
    let near = |frame: &[u8]| {
        let mut pixels = Vec::new();
        for dy in -1..=1 {
            for dx in -1..=1 {
                let x = (on_ring.0.round() as i64 + dx) as usize;
                let y = (on_ring.1.round() as i64 + dy) as usize;
                let at = (y * headless.width as usize + x) * 4;
                pixels.push(frame[at..at + 4].to_vec());
            }
        }
        pixels
    };
    assert_ne!(
        near(&drawn),
        near(&bare),
        "the rotate tool draws its ring around the node"
    );

    assert_eq!(
        r.gizmo_axis_at(on_ring.0, on_ring.1),
        GizmoAxis::Z,
        "a press on the ring grabs Z"
    );
    assert!(r.try_begin_gizmo_drag(on_ring.0, on_ring.1, identity_transform()));
    // A quarter turn on screen, counterclockwise from 45 degrees to 135.
    let turned = r
        .gizmo_drag_to(origin_x - reach, origin_y - reach)
        .expect("a drag is live");
    let (axis, angle) = turned.rotation.to_glam().to_axis_angle();
    assert!(
        axis.z > 0.999 && (angle - std::f32::consts::FRAC_PI_2).abs() < 1e-3,
        "a quarter turn around the ring turns the node a quarter about +Z, got {axis:?} {angle}"
    );
    assert_eq!(turned.position, Vector3::ZERO, "a rotation never moves the node");
}

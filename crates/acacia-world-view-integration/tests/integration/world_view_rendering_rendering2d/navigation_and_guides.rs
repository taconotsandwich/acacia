use acacia_core::{Rect, Vector2};
use acacia_ecs::WorldTransform2D;
use acacia_editor_host::viewport_contract::ViewportViewMode;
use acacia_editor_test_support::rendering2d_fixtures::loaded_sprite_2d;
use acacia_editor_test_support::world_view::node_2d;
use acacia_editor_test_support::world_view::test_world;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::drawing::draw_editor_2d_grid;
use acacia_rendering_editor::viewport::gizmo2d::EDITOR_GIZMO_2D_X;
use acacia_rendering_editor::viewport::gizmo2d::EDITOR_GIZMO_2D_Y;
use acacia_rendering_editor::viewport::test_support::runtime_ui::spawn_sprite_node;
use glam::Vec2;
use glam::Vec3;
use uuid::Uuid;

#[test]
fn editor_2d_pan_and_zoom_drive_the_editor_camera() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(1280, 720);
    let entity = r.app.world.spawn();
    r.app.world.add_component(
        entity,
        acacia_render2d::Camera2D::default()
            .with_zoom(2.0)
            .expect("valid zoom")
            .with_priority(7),
    );
    r.app.world.add_component(entity, WorldTransform2D::identity());

    r.configure_editor_camera_2d();
    r.pan_view(100.0, 50.0);
    r.configure_editor_camera_2d();
    let editor = r.editor_camera_2d().expect("editor camera should exist");
    let transform = *r
        .app
        .world
        .get_component::<WorldTransform2D>(editor)
        .expect("editor camera transform should exist");
    assert!(transform.position().x < 0.0);
    assert!(transform.position().y > 0.0);

    let before = r.editor_camera_2d_world_height().expect("seeded height");
    r.zoom_view(120.0);
    let after = r.editor_camera_2d_world_height().expect("zoomed height");
    assert!(after < before, "positive wheel delta should zoom in");
}

#[test]
fn editor_2d_unity_navigation_gestures_drive_the_editor_camera() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(1280, 720);
    let entity = r.app.world.spawn();
    r.app.world.add_component(
        entity,
        acacia_render2d::Camera2D::default()
            .with_zoom(2.0)
            .expect("valid zoom")
            .with_priority(7),
    );
    r.app.world.add_component(entity, WorldTransform2D::identity());

    r.configure_editor_camera_2d();
    let start = r.editor_camera_2d_position();
    r.orbit_view(80.0, 0.0);
    assert_ne!(
        r.editor_camera_2d_position(),
        start,
        "Alt+left drag must pan in 2D instead of no-oping"
    );
    let after_orbit = r.editor_camera_2d_position();
    r.look_view(0.0, 80.0);
    assert_ne!(
        r.editor_camera_2d_position(),
        after_orbit,
        "right-drag must pan in 2D instead of no-oping"
    );

    let before_fly = r.editor_camera_2d_position();
    let before_height = r.editor_camera_2d_world_height().expect("seeded height");
    r.fly_view(Vec3::new(1.0, 1.0, -1.0), 0.25);
    assert_ne!(r.editor_camera_2d_position(), before_fly, "RMB+WASD must pan in 2D");
    let after_height = r.editor_camera_2d_world_height().expect("fly zoomed height");
    assert!(after_height < before_height, "RMB+E must zoom in in 2D");
}

#[test]
fn editor_2d_gizmo_draws_for_selected_transform2d_node() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(256, 256);
    let renderer =
        acacia_render2d::engine::sprite_renderer_from_handle(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)));
    spawn_sprite_node(&mut r, "sprite", Vec2::ZERO, renderer);
    r.set_selection(&["sprite".to_string()]);
    r.configure_editor_camera_2d();
    r.update_gizmo();
    let mut batch = acacia_gizmos::GizmoPrimitiveBatch::default();
    acacia_gizmos::engine::collect_gizmos_2d(
        &r.app.world.resource::<acacia_gizmos::Gizmos2D>(),
        &acacia_gizmos::GizmoConfigStore::new(),
        &mut batch,
    );
    assert!(!batch.is_empty(), "2D selected node should emit GPU gizmo primitives");

    let mut headless = ViewportRenderer::new_without_gpu(256, 256);
    let h_renderer =
        acacia_render2d::engine::sprite_renderer_from_handle(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)));
    spawn_sprite_node(&mut headless, "sprite", Vec2::ZERO, h_renderer);
    headless.set_selection(&["sprite".to_string()]);
    headless.configure_editor_camera_2d();

    let frame = headless.presentable_frame();
    assert!(
        frame.as_chunks::<4>().0.contains(&EDITOR_GIZMO_2D_X),
        "2D selected node should draw the red X gizmo axis"
    );
    assert!(
        frame.as_chunks::<4>().0.contains(&EDITOR_GIZMO_2D_Y),
        "2D selected node should draw the green Y gizmo axis"
    );
}

#[test]
fn editor_2d_grid_draws_world_axes() {
    let width = 5;
    let height = 5;
    let mut frame = vec![0_u8; width * height * 4];
    for pixel in frame.as_chunks_mut::<4>().0 {
        pixel[3] = 255;
    }
    draw_editor_2d_grid(
        &mut frame,
        width as u32,
        height as u32,
        Rect::from_min_max(Vector2::splat(-2.0), Vector2::splat(2.0)),
        1.0,
        None,
    );

    let axis_intersection = (3 * width + 3) * 4;
    assert!(frame[axis_intersection] > 0 || frame[axis_intersection + 1] > 0 || frame[axis_intersection + 2] > 0);
}

#[test]
fn viewport_view_mode_switches_between_3d_and_2d_navigation() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(1280, 720);
    let entity = r.app.world.spawn();
    r.app.world.add_component(
        entity,
        acacia_render2d::Camera2D::default()
            .with_zoom(2.0)
            .expect("valid zoom")
            .with_priority(7),
    );
    r.app.world.add_component(entity, WorldTransform2D::identity());

    assert_eq!(r.view_mode(), ViewportViewMode::D2);
    r.set_view_mode(ViewportViewMode::D3);
    let start_3d_target = r.editor_camera.target();
    r.pan_view(100.0, 0.0);
    assert_ne!(r.editor_camera.target(), start_3d_target);

    r.set_view_mode(ViewportViewMode::D2);
    r.configure_editor_camera_2d();
    let start_2d = r.editor_camera_2d_position();
    r.pan_view(100.0, 0.0);
    assert_ne!(r.editor_camera_2d_position(), start_2d);
}

/// A chosen 2D mode drives 2D navigation even before the scene holds
/// anything 2D: in an empty scene a pan moves the 2D editor camera, the 2D
/// view is up, and the 3D rig stays where it was.
#[test]
fn chosen_2d_mode_navigates_in_2d_in_an_empty_scene() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(1280, 720);
    r.set_view_mode(ViewportViewMode::D2);
    let start_eye = r.editor_camera.eye();
    let start_target = r.editor_camera.target();
    let start_2d = r.editor_camera_2d_position();

    r.pan_view(100.0, 0.0);

    assert!(r.editor_2d_view_rect().is_some(), "the empty scene shows the 2D view");
    assert!(
        r.editor_camera_2d_position().x < start_2d.x,
        "a pan in 2D mode moves the 2D camera, got {:?} from {start_2d:?}",
        r.editor_camera_2d_position()
    );
    assert_eq!(r.editor_camera.target(), start_target, "the 3D rig stays put");
    assert_eq!(r.editor_camera.eye(), start_eye, "the 3D rig stays put");
}

#[test]
fn viewport_defaults_to_2d_for_2d_only_loaded_world_until_user_selects_mode() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(1280, 720);
    let mut camera_node = node_2d(Uuid::new_v4(), [0.0, 0.0]);
    camera_node.components.insert(
        "Camera2D".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    let world = test_world(vec![camera_node]);

    r.set_world(&world).unwrap();
    assert_eq!(r.view_mode(), ViewportViewMode::D2);

    r.set_view_mode(ViewportViewMode::D3);
    r.reload_world(&world).unwrap();
    assert_eq!(r.view_mode(), ViewportViewMode::D3);
}

#[test]
fn frame_selected_uses_2d_transform_when_no_3d_transform_exists() {
    crate::initialize_editor_registry();
    let mut renderer = ViewportRenderer::new(256, 256);
    let entity = renderer.app.world.spawn();
    renderer.app.world.add_component(
        entity,
        acacia_ecs::Transform2D::identity()
            .with_local_position(Vector2::new(12.0, -8.0))
            .with_local_rotation(0.0)
            .with_local_scale(Vector2::ONE)
            .to_world(),
    );
    renderer.entity_to_node.insert(entity, "selected-2d-node".to_string());
    renderer.set_selection(&["selected-2d-node".to_string()]);

    assert!(renderer.frame_selected());
    assert!((renderer.camera().target() - Vec3::new(12.0, -8.0, 0.0)).length() < 1e-4);
}

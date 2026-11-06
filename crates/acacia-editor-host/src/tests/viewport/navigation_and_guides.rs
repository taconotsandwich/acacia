use super::super::camera::{perspective_projection, view_projection};
use super::*;

#[test]
fn editor_2d_pan_and_zoom_drive_the_editor_camera() {
    let mut r = ViewportRenderer::new(1280, 720);
    let entity = r.app.world.spawn();
    r.app.world.add_component(
        entity,
        acacia_render2d::Camera2D {
            zoom: 2.0,
            priority: 7,
            ..Default::default()
        },
    );
    r.app
        .world
        .add_component(entity, GlobalTransform2D::identity());

    r.configure_editor_camera_2d();
    r.pan_view(100.0, 50.0);
    r.configure_editor_camera_2d();
    let transform = *r
        .app
        .world
        .get_component::<GlobalTransform2D>(r.editor_camera_2d)
        .expect("editor camera transform should exist");
    assert!(transform.position.x < 0.0);
    assert!(transform.position.y > 0.0);

    let before = r.editor_camera_2d_world_height.expect("seeded height");
    r.zoom_view(120.0);
    let after = r.editor_camera_2d_world_height.expect("zoomed height");
    assert!(after < before, "positive wheel delta should zoom in");
}

#[test]
fn editor_2d_unity_navigation_gestures_drive_the_editor_camera() {
    let mut r = ViewportRenderer::new(1280, 720);
    let entity = r.app.world.spawn();
    r.app.world.add_component(
        entity,
        acacia_render2d::Camera2D {
            zoom: 2.0,
            priority: 7,
            ..Default::default()
        },
    );
    r.app
        .world
        .add_component(entity, GlobalTransform2D::identity());

    r.configure_editor_camera_2d();
    let start = r.editor_camera_2d_position;
    r.orbit_view(80.0, 0.0);
    assert_ne!(
        r.editor_camera_2d_position, start,
        "Alt+left drag must pan in 2D instead of no-oping"
    );
    let after_orbit = r.editor_camera_2d_position;
    r.look_view(0.0, 80.0);
    assert_ne!(
        r.editor_camera_2d_position, after_orbit,
        "right-drag must pan in 2D instead of no-oping"
    );

    let before_fly = r.editor_camera_2d_position;
    let before_height = r.editor_camera_2d_world_height.expect("seeded height");
    r.fly_view(Vec3::new(1.0, 1.0, -1.0), 0.25);
    assert_ne!(
        r.editor_camera_2d_position, before_fly,
        "RMB+WASD must pan in 2D"
    );
    let after_height = r.editor_camera_2d_world_height.expect("fly zoomed height");
    assert!(after_height < before_height, "RMB+E must zoom in in 2D");
}

#[test]
fn editor_2d_gizmo_draws_for_selected_transform2d_node() {
    let mut r = ViewportRenderer::new(256, 256);
    let renderer =
        acacia_render2d::SpriteRenderer::new(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)));
    spawn_sprite_node(&mut r, "sprite", Vec2::ZERO, renderer);
    r.set_selection(Some("sprite".to_string()));
    r.configure_editor_camera_2d();

    let frame = r.presentable_frame();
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
        acacia_render2d::Rect2::new(Vec2::splat(-2.0), Vec2::splat(2.0)),
    );

    let axis_intersection = (3 * width + 3) * 4;
    assert!(
        frame[axis_intersection] > 0
            || frame[axis_intersection + 1] > 0
            || frame[axis_intersection + 2] > 0
    );
}

#[test]
fn editor_camera_default_frames_origin_from_unit_diagonal() {
    let camera = EditorCamera::default();
    let eye = camera.eye();

    assert!((eye - Vec3::new(1.0, 1.0, 1.0)).length() < 1.0e-5);
    assert!((camera.target() - Vec3::ZERO).length() < 1.0e-6);

    let forward = camera.global_transform().rotation * Vec3::Z;
    assert!((forward.normalize() + Vec3::ONE.normalize()).length() < 1.0e-5);
}

#[test]
fn viewport_view_mode_switches_between_3d_and_2d_navigation() {
    let mut r = ViewportRenderer::new(1280, 720);
    let entity = r.app.world.spawn();
    r.app.world.add_component(
        entity,
        acacia_render2d::Camera2D {
            zoom: 2.0,
            priority: 7,
            ..Default::default()
        },
    );
    r.app
        .world
        .add_component(entity, GlobalTransform2D::identity());

    assert_eq!(r.view_mode(), ViewportViewMode::D2);
    r.set_view_mode(ViewportViewMode::D3);
    let start_3d_target = r.editor_camera.target();
    r.pan_view(100.0, 0.0);
    assert_ne!(r.editor_camera.target(), start_3d_target);

    r.set_view_mode(ViewportViewMode::D2);
    r.configure_editor_camera_2d();
    let start_2d = r.editor_camera_2d_position;
    r.pan_view(100.0, 0.0);
    assert_ne!(r.editor_camera_2d_position, start_2d);
}

/// A chosen 2D mode drives 2D navigation even before the scene holds
/// anything 2D: in an empty scene a pan moves the 2D editor camera, the 2D
/// view is up, and the 3D rig stays where it was.
#[test]
fn chosen_2d_mode_navigates_in_2d_in_an_empty_scene() {
    let mut r = ViewportRenderer::new(1280, 720);
    r.set_view_mode(ViewportViewMode::D2);
    let start_eye = r.editor_camera.eye();
    let start_target = r.editor_camera.target();
    let start_2d = r.editor_camera_2d_position;

    r.pan_view(100.0, 0.0);

    assert!(
        r.editor_2d_view_rect().is_some(),
        "the empty scene shows the 2D view"
    );
    assert!(
        r.editor_camera_2d_position.x < start_2d.x,
        "a pan in 2D mode moves the 2D camera, got {:?} from {start_2d:?}",
        r.editor_camera_2d_position
    );
    assert_eq!(
        r.editor_camera.target(),
        start_target,
        "the 3D rig stays put"
    );
    assert_eq!(r.editor_camera.eye(), start_eye, "the 3D rig stays put");
}

#[test]
fn viewport_defaults_to_2d_for_2d_only_loaded_world_until_user_selects_mode() {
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

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn a_screen_rect_marks_the_requested_edges() {
    let width = 8;
    let height = 8;
    let mut frame = vec![0_u8; width * height * 4];
    for pixel in frame.as_chunks_mut::<4>().0 {
        pixel[3] = 255;
    }

    let mut marks = OverlayMarks::new(width as u32, height as u32);
    marks.screen_rect([1, 2, 4, 3], [255, 0, 0, 255]);
    marks.paint(&mut frame, None);

    let top_left = (2 * width + 1) * 4;
    let bottom_right = (5 * width + 5) * 4;
    assert_eq!(frame[top_left], 255);
    assert_eq!(frame[bottom_right], 255);
}

#[test]
fn ray_aabb_hits_box_ahead_and_misses_to_the_side() {
    // From -Z aimed along +Z, a unit box at the origin is entered at t ~= 4.
    let hit = ray_aabb(
        Vec3::new(0.0, 0.0, -5.0),
        Vec3::Z,
        Vec3::splat(-1.0),
        Vec3::splat(1.0),
    );
    assert!((hit.expect("ray should hit") - 4.0).abs() < 1e-4);

    // Same origin aimed along +X never enters the box.
    assert!(
        ray_aabb(
            Vec3::new(0.0, 0.0, -5.0),
            Vec3::X,
            Vec3::splat(-1.0),
            Vec3::splat(1.0),
        )
        .is_none()
    );
}

#[test]
fn ray_aabb_world_tracks_the_entity_transform() {
    let (min, max) = ([-0.5, -0.5, -0.5], [0.5, 0.5, 0.5]);
    let origin = Vec3::new(0.0, 0.0, -5.0);
    let dir = Vec3::Z;
    assert!(ray_aabb_world(origin, dir, min, max, &at(Vec3::ZERO)).is_some());
    // Translated far aside, the same ray misses it.
    assert!(ray_aabb_world(origin, dir, min, max, &at(Vec3::new(100.0, 0.0, 0.0))).is_none());
}

#[test]
fn camera_ray_center_aims_along_the_view_and_hits_a_centered_cube() {
    // Local +Z is the forward direction (matching `Camera3D::view_matrix`
    // and `Transform3D.Forward`), so an identity-rotation camera at (0,0,-5)
    // looks along +Z toward a cube at the origin.
    let eye = at(Vec3::new(0.0, 0.0, -5.0));
    let view_proj = view_projection(&eye, perspective_projection(1.0));
    let (origin, dir) = camera_ray_through_pixel(view_proj, 256.0, 256.0, 128.0, 128.0);
    assert!(
        (origin - Vec3::new(0.0, 0.0, -4.9)).length() < 1e-4,
        "the ray should start on the near plane ahead of the eye, starts at {origin:?}"
    );
    assert!(
        dir.z > 0.99,
        "center ray should point along +Z, got {dir:?}"
    );
    assert!(ray_aabb_world(origin, dir, [-0.5; 3], [0.5; 3], &at(Vec3::ZERO)).is_some());
}

#[test]
fn camera_ray_top_pixel_tilts_upward() {
    let eye = at(Vec3::new(0.0, 0.0, -5.0));
    let view_proj = view_projection(&eye, perspective_projection(1.0));
    let (_, dir) = camera_ray_through_pixel(view_proj, 256.0, 256.0, 128.0, 10.0);
    assert!(
        dir.y > 0.0,
        "top-of-screen ray should tilt upward, got {dir:?}"
    );
}

#[test]
fn pick_node_at_selects_the_cube_the_camera_frames() {
    // The default editor camera frames the origin, so a cube there is under
    // the center pixel. This exercises camera_ray + bounds test + id mapping.
    let mut renderer = ViewportRenderer::new(256, 256);
    let entity = renderer.app.world.spawn();
    renderer.app.world.add_component(entity, at(Vec3::ZERO));
    let handle = Handle::<Mesh>::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(cube_mesh());
    renderer.app.world.add_component(
        entity,
        MeshFilter3D {
            mesh: handle,
            lod_meshes: Vec::new(),
        },
    );
    renderer
        .entity_to_node
        .insert(entity, "cube-node".to_string());

    assert_eq!(
        renderer.pick_node_at(128.0, 128.0).as_deref(),
        Some("cube-node")
    );
}

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn pick_node_at_selects_world_space_canvas3d() {
    let mut renderer = ViewportRenderer::new(256, 256);
    let entity = renderer.app.world.spawn();
    renderer.app.world.add_component(entity, at(Vec3::ZERO));
    renderer
        .app
        .world
        .add_component(entity, world_space_canvas(entity, [2.0, 2.0], 0));
    renderer
        .entity_to_node
        .insert(entity, "canvas-node".to_string());

    assert_eq!(
        renderer.pick_node_at(128.0, 128.0).as_deref(),
        Some("canvas-node")
    );
}

#[test]
fn frame_selected_targets_the_selected_node_transform() {
    let mut renderer = ViewportRenderer::new(256, 256);
    node_at(&mut renderer, "selected-node", Vec3::new(3.0, 4.0, -2.0));
    renderer.set_selection(Some("selected-node".to_string()));

    assert!(renderer.frame_selected());
    assert!((renderer.camera().target() - Vec3::new(3.0, 4.0, -2.0)).length() < 1e-4);
}

#[test]
fn frame_selected_uses_2d_transform_when_no_3d_transform_exists() {
    let mut renderer = ViewportRenderer::new(256, 256);
    let entity = renderer.app.world.spawn();
    renderer.app.world.add_component(
        entity,
        GlobalTransform2D {
            position: Vec2::new(12.0, -8.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );
    renderer
        .entity_to_node
        .insert(entity, "selected-2d-node".to_string());
    renderer.set_selection(Some("selected-2d-node".to_string()));

    assert!(renderer.frame_selected());
    assert!((renderer.camera().target() - Vec3::new(12.0, -8.0, 0.0)).length() < 1e-4);
}

/// A component editor's frame bounds are a box in the node's own space: a
/// 3D node's rotation and scale carry it into the world, and a 2D node's
/// angle and scale carry its x and y.
#[test]
fn frame_node_bounds_frames_a_box_in_the_node_space() {
    use std::f32::consts::FRAC_PI_2;
    let mut renderer = ViewportRenderer::new(256, 256);
    let solid = renderer.app.world.spawn();
    renderer.app.world.add_component(
        solid,
        GlobalTransform3D {
            position: Vec3::new(1.0, 0.0, 0.0),
            rotation: Quat::from_rotation_y(FRAC_PI_2),
            scale: Vec3::splat(2.0),
        },
    );
    renderer.entity_to_node.insert(solid, "solid".to_string());
    let flat = renderer.app.world.spawn();
    renderer.app.world.add_component(
        flat,
        GlobalTransform2D {
            position: Vec2::new(10.0, 0.0),
            rotation: FRAC_PI_2,
            scale: Vec2::new(2.0, 1.0),
        },
    );
    renderer.entity_to_node.insert(flat, "flat".to_string());
    let distance = |renderer: &mut ViewportRenderer| {
        let camera = renderer.camera();
        camera.eye().distance(camera.target())
    };

    assert!(renderer.frame_node_bounds("solid", Vec3::X, Vec3::new(1.0, 2.0, 2.0)));
    assert!((renderer.camera().target() - Vec3::new(1.0, 0.0, -2.0)).length() < 1e-4);
    assert!((distance(&mut renderer) - 6.0 * 2.5).abs() < 1e-3);

    assert!(renderer.frame_node_bounds(
        "flat",
        Vec3::new(1.0, 3.0, 9.0),
        Vec3::new(3.0, 4.0, 100.0)
    ));
    assert!((renderer.camera().target() - Vec3::new(7.0, 2.0, 0.0)).length() < 1e-4);
    assert!((distance(&mut renderer) - 52.0_f32.sqrt() * 2.5).abs() < 1e-3);

    assert!(!renderer.frame_node_bounds("missing", Vec3::ZERO, Vec3::ONE));
}

/// Regression coverage for dogfood E15: adding a light gave zero visual
/// confirmation in the viewport. `presentable_frame` is the exact path the
/// live UI calls (`poll_pending_frame`), so this exercises the real
/// draw_authoring_guides -> draw_light_guides call chain, not just the
/// drawing primitive in isolation.
#[test]
fn point_light_guide_draws_a_visible_marker_in_the_presented_frame() {
    let mut r = ViewportRenderer::new(64, 64);
    let entity = r.app.world.spawn();
    r.app.world.add_component(entity, at(Vec3::ZERO));
    r.app.world.add_component(entity, PointLight3D::default());

    let frame = r.presentable_frame();
    assert!(
        frame
            .as_chunks::<4>()
            .0
            .iter()
            .any(|px| px[0] != 0 || px[1] != 0 || px[2] != 0),
        "adding a PointLight3D should paint a visible guide marker over the opaque-black base frame"
    );
}

/// Directional/spot lights also draw a forward direction indicator (unlike a
/// point light, which is omnidirectional); this exercises that second draw
/// call in the same chain.
#[test]
fn directional_light_guide_draws_a_marker_and_direction_indicator() {
    let mut r = ViewportRenderer::new(64, 64);
    let entity = r.app.world.spawn();
    r.app.world.add_component(entity, at(Vec3::ZERO));
    r.app
        .world
        .add_component(entity, DirectionalLight3D::default());

    let frame = r.presentable_frame();
    assert!(
        frame
            .as_chunks::<4>()
            .0
            .iter()
            .any(|px| px[0] != 0 || px[1] != 0 || px[2] != 0),
        "adding a DirectionalLight3D should paint a visible guide marker over the opaque-black base frame"
    );
}

/// Pixels the authoring guides paint over the black base frame for one
/// light at the origin.
fn light_guide_pixels(add_light: impl FnOnce(&mut ViewportRenderer, acacia_core::Entity)) -> usize {
    let mut r = ViewportRenderer::new(64, 64);
    let entity = r.app.world.spawn();
    r.app.world.add_component(entity, at(Vec3::ZERO));
    add_light(&mut r, entity);
    r.presentable_frame()
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[0] != 0 || px[1] != 0 || px[2] != 0)
        .count()
}

/// An area light's guide outlines the light at its authored size, so a
/// larger light paints a longer outline.
#[test]
fn rect_light_guide_outlines_the_light_at_its_size() {
    let rect = |size: f32| {
        light_guide_pixels(|r, entity| {
            r.app.world.add_component(
                entity,
                acacia_light3d::RectLight {
                    size: glam::Vec2::splat(size),
                    ..Default::default()
                },
            )
        })
    };
    let (small, large) = (rect(0.4), rect(0.8));
    assert!(small > 0, "a RectLight should paint a guide");
    assert!(
        large > small,
        "a larger RectLight should paint a longer outline ({large} <= {small} pixels)"
    );
}

#[test]
fn disc_light_guide_outlines_the_light_at_its_radius() {
    let disc = |radius: f32| {
        light_guide_pixels(|r, entity| {
            r.app.world.add_component(
                entity,
                acacia_light3d::DiscLight {
                    radius,
                    ..Default::default()
                },
            )
        })
    };
    let (small, large) = (disc(0.2), disc(0.4));
    assert!(small > 0, "a DiscLight should paint a guide");
    assert!(
        large > small,
        "a larger DiscLight should paint a longer outline ({large} <= {small} pixels)"
    );
}

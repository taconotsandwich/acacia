use acacia_core::AssetId;
use acacia_ecs::GlobalTransform2D;
use acacia_ecs::GlobalTransform3D;
use acacia_editor_test_support::world_view::at;
use acacia_light3d::DirectionalLight3D;
use acacia_light3d::PointLight3D;
use acacia_loader::Handle;
use acacia_mesh::Mesh;
use acacia_mesh::cube_mesh;
use acacia_render3d::components::MeshFilter3D;
use acacia_rendering_editor::viewport::EditorCamera;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::test_support::gizmo::node_at;
use acacia_rendering_editor::viewport::test_support::navigation_and_guides::light_guide_pixels;
use glam::Quat;
use glam::Vec2;
use glam::Vec3;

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
fn pick_node_at_selects_the_cube_the_camera_frames() {
    crate::initialize_editor_registry();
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

#[test]
fn frame_selected_targets_the_selected_node_transform() {
    crate::initialize_editor_registry();
    let mut renderer = ViewportRenderer::new(256, 256);
    node_at(&mut renderer, "selected-node", Vec3::new(3.0, 4.0, -2.0));
    renderer.set_selection(Some("selected-node".to_string()));

    assert!(renderer.frame_selected());
    assert!((renderer.camera().target() - Vec3::new(3.0, 4.0, -2.0)).length() < 1e-4);
}

/// A component editor's frame bounds are a box in the node's own space: a
/// 3D node's rotation and scale carry it into the world, and a 2D node's
/// angle and scale carry its x and y.
#[test]
fn frame_node_bounds_frames_a_box_in_the_node_space() {
    crate::initialize_editor_registry();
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
    crate::initialize_editor_registry();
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
    crate::initialize_editor_registry();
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

/// An area light's guide outlines the light at its authored size, so a
/// larger light paints a longer outline.
#[test]
fn rect_light_guide_outlines_the_light_at_its_size() {
    crate::initialize_editor_registry();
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
    crate::initialize_editor_registry();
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

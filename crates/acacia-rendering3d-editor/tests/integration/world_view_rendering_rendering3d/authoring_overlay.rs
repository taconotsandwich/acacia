use acacia_core::{Quaternion, Vector3};
use acacia_editor_host::world_view::WorldView;
use acacia_editor_protocol::viewport::{GizmoDepthMode, GizmoShape, ToolShape};
use acacia_editor_test_support::world_view::at;
use acacia_light3d::PointLight3D;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::test_support::authoring_overlay::lit_renderer;
use acacia_rendering_editor::viewport::test_support::authoring_overlay::painted;
use glam::Vec3;

#[test]
fn selecting_a_guided_node_paints_the_overlay_again() {
    crate::initialize_editor_registry();
    let (mut r, _) = lit_renderer();
    let first = painted(&mut r);

    r.set_selection(&["light".to_string()]);
    let selected = painted(&mut r);

    assert_ne!(selected.revision, first.revision);
}

#[test]
fn moving_a_guided_light_paints_the_overlay_again() {
    crate::initialize_editor_registry();
    let (mut r, light) = lit_renderer();
    let first = painted(&mut r);

    r.app.world.add_component(light, at(Vec3::new(0.25, 0.0, 0.0)));
    let moved = painted(&mut r);

    assert_ne!(moved.revision, first.revision);
}

#[test]
fn an_overlay_drawing_the_same_marks_is_not_painted_again() {
    crate::initialize_editor_registry();
    let (mut r, _) = lit_renderer();

    let first = painted(&mut r);
    let second = painted(&mut r);

    assert_eq!(second.revision, first.revision);
    assert!(
        std::sync::Arc::ptr_eq(&second.pixels, &first.pixels),
        "an unchanged overlay should share the pixels painted for it"
    );
}

#[test]
fn moving_the_editor_camera_paints_the_overlay_again() {
    crate::initialize_editor_registry();
    let (mut r, _) = lit_renderer();
    let first = painted(&mut r);

    r.orbit_view(40.0, 10.0);
    let moved = painted(&mut r);

    assert_ne!(moved.revision, first.revision);
}

#[test]
fn resizing_paints_the_overlay_again_at_the_new_size() {
    crate::initialize_editor_registry();
    let (mut r, _) = lit_renderer();
    let first = painted(&mut r);

    r.resize(80, 48);
    let resized = painted(&mut r);

    assert_ne!(resized.revision, first.revision);
    assert_eq!(resized.pixels.len(), 80 * 48 * 4);
}

#[test]
fn an_overlay_that_draws_nothing_is_not_painted() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(64, 64);

    assert!(
        r.authoring_overlay().is_none(),
        "a viewport with nothing to guide should paint no overlay"
    );
}

#[test]
fn an_overlay_drawn_again_after_drawing_nothing_has_a_new_revision() {
    crate::initialize_editor_registry();
    let (mut r, light) = lit_renderer();
    let first = painted(&mut r);

    assert!(r.app.world.remove_component::<PointLight3D>(light));
    assert!(r.authoring_overlay().is_none());
    r.app.world.add_component(light, PointLight3D::default());
    let again = painted(&mut r);

    assert_ne!(
        again.revision, first.revision,
        "a frontend still showing the first overlay must not take the new one for it"
    );
}

#[test]
fn gizmo_drawer_lines_bypass_the_2d_overlay() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(64, 64);
    r.set_extension_gizmos(vec![GizmoShape::Line {
        from: [-1.0, 0.0, 0.0],
        to: [1.0, 0.0, 0.0],
        color: [0.0, 1.0, 0.0, 1.0],
    }]);

    assert!(
        r.authoring_overlay().is_none(),
        "gizmo drawer lines are depth-tested through Gizmos3D, not painted on the 2D overlay"
    );
    assert_eq!(r.extension_gizmos().len(), 1);
}

#[test]
fn gizmo_drawer_points_bypass_the_2d_overlay() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(64, 64);
    let target = r.camera().target();
    r.set_extension_gizmos(vec![GizmoShape::Point {
        position: target.to_array(),
        color: [0.0, 0.0, 1.0, 1.0],
    }]);

    assert!(
        r.authoring_overlay().is_none(),
        "gizmo drawer points are depth-tested through Gizmos3D, not painted on the 2D overlay"
    );
    assert_eq!(r.extension_gizmos().len(), 1);
}

#[test]
fn the_active_tools_lines_paint_the_overlay() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(64, 64);
    let red = [255, 0, 0, 255];

    r.set_tool_shapes(vec![ToolShape::Line {
        from: [-1.0, 0.0, 0.0],
        to: [1.0, 0.0, 0.0],
        color: [1.0, 0.0, 0.0, 1.0],
        depth_mode: GizmoDepthMode::Overlay,
    }]);
    let drawn = r
        .authoring_overlay()
        .expect("a tool line should draw an authoring overlay");
    assert!(
        drawn.pixels.as_chunks::<4>().0.contains(&red),
        "the tool's line should be painted in its colour"
    );

    r.set_tool_shapes(Vec::new());
    assert!(
        r.authoring_overlay().is_none(),
        "a tool that draws nothing should leave no overlay"
    );
}

#[test]
fn gizmo_drawer_lines_are_depth_tested_against_3d_geometry() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(64, 64);
    if !acacia_rendering_editor::viewport::gpu_ready_or_skip(r.gpu_ready()) {
        return;
    }
    let material = acacia_render3d::components::MaterialId(acacia_core::AssetId::new());
    r.app
        .world
        .get_resource_mut::<acacia_material::MaterialStore>()
        .expect("editor viewport registers a MaterialStore")
        .insert(
            material,
            acacia_material::UnlitMaterial::default().with_base_color(acacia_core::Color::new(1.0, 0.0, 0.0, 1.0)),
        );
    let mesh = acacia_loader::Handle::<acacia_mesh::Mesh>::new(acacia_core::AssetId::new());
    acacia_loader::engine::handle_set_loading(&mesh);
    acacia_loader::engine::handle_set_loaded(&mesh, acacia_mesh::cube_mesh());
    let cube = r.app.world.spawn();
    r.app
        .world
        .add_component(cube, acacia_render3d::engine::mesh_filter_from_handle(mesh));
    r.app.world.add_component(
        cube,
        acacia_render3d::components::MeshRenderer::default().with_material(material.into()),
    );
    r.app.world.add_component(
        cube,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::ZERO)
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::splat(1.0))
            .to_world(),
    );
    let is_yellow = |px: [u8; 4]| px[0] > 200 && px[1] > 200 && px[2] < 50;
    let count_yellow = |pixels: &[u8]| pixels.as_chunks::<4>().0.iter().filter(|px| is_yellow(**px)).count();
    let yellow = [1.0, 1.0, 0.0, 1.0];

    // Default editor camera sits at (1, 1, 1) looking at the origin.
    r.set_extension_gizmos(vec![GizmoShape::Line {
        from: [0.55, 0.7, 0.85],
        to: [0.85, 0.7, 0.55],
        color: yellow,
    }]);
    let front_pixels = r
        .capture_frame(
            acacia_editor::viewport::ViewportSurfaceKind::EditorWorld,
            acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();
    let front_yellow = count_yellow(&front_pixels);
    assert!(
        front_yellow > 0,
        "a gizmo line in front of the cube must be visible (got {front_yellow} yellow pixels)"
    );

    r.set_extension_gizmos(vec![GizmoShape::Line {
        from: [-0.85, -0.7, -0.55],
        to: [-0.55, -0.7, -0.85],
        color: yellow,
    }]);
    let behind_pixels = r
        .capture_frame(
            acacia_editor::viewport::ViewportSurfaceKind::EditorWorld,
            acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();
    let behind_yellow = count_yellow(&behind_pixels);
    assert_eq!(
        behind_yellow, 0,
        "a gizmo line behind the cube must be occluded (got {behind_yellow} yellow pixels)"
    );
}

#[test]
fn filled_gizmo_box_with_negative_size_is_visible() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(64, 64);
    if !acacia_rendering_editor::viewport::gpu_ready_or_skip(r.gpu_ready()) {
        return;
    }
    r.set_extension_gizmos(vec![GizmoShape::Box {
        center: [0.0; 3],
        rotation: [0.0, 0.0, 0.0, 1.0],
        size: [-0.5, -0.5, -0.5],
        color: [0.0, 1.0, 0.0, 1.0],
    }]);
    let pixels = r
        .capture_frame(
            acacia_editor::viewport::ViewportSurfaceKind::EditorWorld,
            acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();
    let green = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[1] > 180 && px[0] < 80 && px[2] < 80)
        .count();
    assert!(
        green > 50,
        "a filled gizmo box with negative size must not be culled (got {green} green pixels)"
    );
}

#[test]
fn gizmo_drawer_labels_draw_on_top_of_3d_geometry() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(64, 64);
    if !acacia_rendering_editor::viewport::gpu_ready_or_skip(r.gpu_ready()) {
        return;
    }
    let material = acacia_render3d::components::MaterialId(acacia_core::AssetId::new());
    r.app
        .world
        .get_resource_mut::<acacia_material::MaterialStore>()
        .expect("editor viewport registers a MaterialStore")
        .insert(
            material,
            acacia_material::UnlitMaterial::default().with_base_color(acacia_core::Color::new(1.0, 0.0, 0.0, 1.0)),
        );
    let mesh = acacia_loader::Handle::<acacia_mesh::Mesh>::new(acacia_core::AssetId::new());
    acacia_loader::engine::handle_set_loading(&mesh);
    acacia_loader::engine::handle_set_loaded(&mesh, acacia_mesh::cube_mesh());
    let cube = r.app.world.spawn();
    r.app
        .world
        .add_component(cube, acacia_render3d::engine::mesh_filter_from_handle(mesh));
    r.app.world.add_component(
        cube,
        acacia_render3d::components::MeshRenderer::default().with_material(material.into()),
    );
    r.app.world.add_component(
        cube,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::ZERO)
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::splat(1.0))
            .to_world(),
    );
    let count_yellow = |pixels: &[u8]| {
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] > 180 && px[1] > 120 && px[2] < 80)
            .count()
    };
    let yellow = [1.0, 1.0, 0.0, 1.0];

    // Default editor camera sits at (1, 1, 1) looking at the origin; this anchor
    // sits behind the cube and must still draw on top.
    r.set_extension_gizmos(vec![GizmoShape::Label {
        position: [-0.55, -0.55, -0.55],
        text: "HI".into(),
        color: yellow,
        size_px: None,
    }]);
    let behind_cube = r
        .capture_frame(
            acacia_editor::viewport::ViewportSurfaceKind::EditorWorld,
            acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();
    let yellow_pixels = count_yellow(&behind_cube);
    assert!(
        yellow_pixels > 10,
        "a gizmo label behind 3D geometry must still draw on top (got {yellow_pixels} yellow pixels)"
    );

    // An anchor behind the camera must draw nothing.
    r.set_extension_gizmos(vec![GizmoShape::Label {
        position: [5.0, 5.0, 5.0],
        text: "HI".into(),
        color: yellow,
        size_px: None,
    }]);
    let behind_camera = r
        .capture_frame(
            acacia_editor::viewport::ViewportSurfaceKind::EditorWorld,
            acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();
    let behind_camera_yellow = count_yellow(&behind_camera);
    assert_eq!(
        behind_camera_yellow, 0,
        "a gizmo label behind the 3D camera must draw nothing (got {behind_camera_yellow} yellow pixels)"
    );
}

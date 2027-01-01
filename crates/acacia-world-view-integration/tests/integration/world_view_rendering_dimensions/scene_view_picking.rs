use acacia_core::Vector2;
use acacia_editor_host::viewport_contract::ViewportViewMode;
use acacia_editor_test_support::rendering2d_fixtures::loaded_sprite_2d;
use acacia_editor_test_support::world_view::at;
use acacia_gizmos::GizmoCameraView;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::camera::perspective_pose;
use acacia_rendering_editor::viewport::test_support::runtime_ui::spawn_sprite_node;
use acacia_rendering_editor::viewport::test_support::scene_view_picking::assert_bounds_near;
use acacia_rendering_editor::viewport::test_support::scene_view_picking::framed_height;
use acacia_rendering_editor::viewport::test_support::scene_view_picking::pick_at_world;
use acacia_rendering_editor::viewport::test_support::scene_view_picking::screen_bounds_2d;
use acacia_rendering_editor::viewport::test_support::scene_view_picking::selection_outline;
use acacia_rendering_editor::viewport::test_support::scene_view_picking::spawn_cube_node;
use acacia_rendering_editor::viewport::test_support::scene_view_picking::sprite_064;
use acacia_rendering3d_editor::world_view::camera::camera_of;
use acacia_rendering3d_editor::world_view::camera::view_projection;
use glam::Vec2;
use glam::Vec3;

/// The default editor camera looks at the origin from (1, 1, 1), so the
/// centre ray crosses the z = 0 plane at the origin.
#[test]
fn the_3d_view_picks_a_sprite_where_the_ray_crosses_its_plane() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(256, 256);
    r.set_view_mode(ViewportViewMode::D3);
    spawn_sprite_node(&mut r, "sprite", Vec2::ZERO, sprite_064());

    assert_eq!(r.pick_node_at(128.0, 128.0).as_deref(), Some("sprite"));
    assert_eq!(r.pick_node_at(2.0, 2.0), None);
}

#[test]
fn the_2d_view_projects_and_picks_nodes_across_the_full_ortho_depth() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(256, 256);
    r.set_view_mode(ViewportViewMode::D2);
    spawn_cube_node(&mut r, "near_cube", Vec3::new(0.0, 0.0, 500.0), 1.0);
    r.configure_editor_camera_2d();
    assert_eq!(
        r.screen_point([0.0, 0.0, 500.0]),
        Some([128, 128]),
        "node at z = 500 must project in the 2D view"
    );
    assert_eq!(
        r.pick_node_at(128.0, 128.0).as_deref(),
        Some("near_cube"),
        "node at z = 500 must be pickable in the 2D view"
    );

    let mut r_far = ViewportRenderer::new(256, 256);
    r_far.set_view_mode(ViewportViewMode::D2);
    spawn_cube_node(&mut r_far, "far_cube", Vec3::new(0.0, 0.0, -950.0), 1.0);
    r_far.configure_editor_camera_2d();
    assert_eq!(
        r_far.screen_point([0.0, 0.0, -950.0]),
        Some([128, 128]),
        "node at z = -950 must project in the 2D view"
    );
    assert_eq!(
        r_far.pick_node_at(128.0, 128.0).as_deref(),
        Some("far_cube"),
        "node at z = -950 must be pickable in the 2D view"
    );
}

#[test]
fn the_3d_view_picks_the_nearer_of_a_sprite_and_a_mesh() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(256, 256);
    r.set_view_mode(ViewportViewMode::D3);
    spawn_sprite_node(&mut r, "sprite", Vec2::ZERO, sprite_064());
    let cube = spawn_cube_node(&mut r, "cube", Vec3::splat(-0.5), 0.2);

    assert_eq!(
        r.pick_node_at(128.0, 128.0).as_deref(),
        Some("sprite"),
        "the sprite lies between the camera and the cube"
    );

    r.app.world.add_component(cube, at(Vec3::splat(0.5)));
    assert_eq!(
        r.pick_node_at(128.0, 128.0).as_deref(),
        Some("cube"),
        "the cube lies between the camera and the sprite"
    );
}

/// At zoom 1 and 100 pixels per unit the 256-pixel view spans 2.56 units.
#[test]
fn the_2d_view_picks_a_mesh_through_its_orthographic_camera() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(256, 256);
    r.set_view_mode(ViewportViewMode::D2);
    spawn_cube_node(&mut r, "cube", Vec3::ZERO, 1.0);
    let small = acacia_render2d::engine::sprite_renderer_from_handle(loaded_sprite_2d(32.0, 100.0, Vec2::splat(0.5)));
    spawn_sprite_node(&mut r, "sprite", Vec2::splat(0.25), small);
    r.configure_editor_camera_2d();

    assert_eq!(pick_at_world(&r, Vec2::splat(-0.25)).as_deref(), Some("cube"));
    assert_eq!(
        pick_at_world(&r, Vec2::splat(0.25)).as_deref(),
        Some("sprite"),
        "the 2D layer draws over the 3D world"
    );
    assert_eq!(pick_at_world(&r, Vec2::splat(1.0)), None);
}

#[test]
fn the_2d_view_outlines_a_selected_mesh_where_it_draws_it() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(256, 256);
    r.set_view_mode(ViewportViewMode::D2);
    spawn_cube_node(&mut r, "cube", Vec3::new(-0.6, 0.6, 0.0), 0.4);
    spawn_sprite_node(&mut r, "sprite", Vec2::new(0.6, -0.6), sprite_064());
    r.configure_editor_camera_2d();
    r.set_selection(&["cube".to_string()]);

    assert_bounds_near(
        selection_outline(&r),
        screen_bounds_2d(&r, Vec2::new(-0.8, 0.4), Vec2::new(-0.4, 0.8)),
    );
}

#[test]
fn the_2d_view_outlines_a_selected_sprite() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(256, 256);
    r.set_view_mode(ViewportViewMode::D2);
    spawn_sprite_node(&mut r, "sprite", Vec2::new(0.5, -0.25), sprite_064());
    r.configure_editor_camera_2d();
    r.set_selection(&["sprite".to_string()]);

    assert_bounds_near(
        selection_outline(&r),
        screen_bounds_2d(&r, Vec2::new(0.18, -0.57), Vec2::new(0.82, 0.07)),
    );
}

/// The outline is the sprite's square on the z = 0 plane, seen by the orbit
/// camera in perspective.
#[test]
fn the_3d_view_outlines_a_selected_sprite() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(256, 256);
    r.set_view_mode(ViewportViewMode::D3);
    spawn_sprite_node(&mut r, "sprite", Vec2::ZERO, sprite_064());
    r.set_selection(&["sprite".to_string()]);

    let (transform, projection, lens) = camera_of(perspective_pose(r.editor_camera.world_transform(), 1.0));
    let view_proj = view_projection(&transform, projection, lens);
    let camera = GizmoCameraView::from_view_proj(
        r.editor_camera.eye(),
        (r.editor_camera.target() - r.editor_camera.eye()).normalize(),
        Vec3::Y,
        view_proj,
        Vec2::new(256.0, 256.0),
        std::f32::consts::FRAC_PI_3,
    );
    let square = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| {
        let point = camera
            .world_to_screen(Vec3::new(0.32 * x, 0.32 * y, 0.0))
            .expect("the square is in view");
        (point.x.round() as i32, point.y.round() as i32)
    });
    let expected = square
        .iter()
        .fold((i32::MAX, i32::MAX, i32::MIN, i32::MIN), |(x0, y0, x1, y1), &(x, y)| {
            (x0.min(x), y0.min(y), x1.max(x), y1.max(y))
        });
    assert_bounds_near(selection_outline(&r), expected);
}

#[test]
fn framing_in_the_2d_view_zooms_to_fit_the_node() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(256, 256);
    r.set_view_mode(ViewportViewMode::D2);
    spawn_sprite_node(&mut r, "sprite", Vec2::new(3.0, 4.0), sprite_064());
    spawn_cube_node(&mut r, "cube", Vec3::new(-2.0, 1.0, 0.0), 2.0);

    assert!(r.frame_node("sprite"));
    assert_eq!(r.editor_camera_2d_position(), Vec2::new(3.0, 4.0));
    let height = r.editor_camera_2d_world_height().expect("a framed 2D view");
    let sprite_radius = 0.32 * std::f32::consts::SQRT_2;
    assert!(
        (height - framed_height(sprite_radius)).abs() < 1e-4,
        "the 2D view should fit the sprite, shows {height} units"
    );

    assert!(r.frame_node("cube"));
    assert_eq!(r.editor_camera_2d_position(), Vec2::new(-2.0, 1.0));
    let height = r.editor_camera_2d_world_height().expect("a framed 2D view");
    let cube_radius = 3.0_f32.sqrt();
    assert!(
        (height - framed_height(cube_radius)).abs() < 1e-4,
        "the 2D view should fit the cube, shows {height} units"
    );
}

/// A sprite pivoted at its bottom-left corner is framed at its centre.
#[test]
fn framing_in_the_3d_view_fits_a_sprite() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(256, 256);
    r.set_view_mode(ViewportViewMode::D3);
    let cornered = sprite_064().with_pivot_mode(acacia_render2d::PivotMode::Override(Vector2::ZERO));
    spawn_sprite_node(&mut r, "sprite", Vec2::new(3.0, 4.0), cornered);

    assert!(r.frame_node("sprite"));
    let target = r.camera().target();
    assert!(
        (target - Vec3::new(3.32, 4.32, 0.0)).length() < 1e-4,
        "framed at {target:?}"
    );
    let distance = (r.camera().eye() - target).length();
    assert!(
        (distance - 2.5 * 0.32 * std::f32::consts::SQRT_2).abs() < 1e-4,
        "framed from {distance} units"
    );
}

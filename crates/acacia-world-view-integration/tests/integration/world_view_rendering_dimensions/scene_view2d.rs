use acacia_core::Color;
use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_editor_host::viewport_contract::ViewportViewMode;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::gpu_ready_or_skip;
use acacia_rendering_editor::viewport::test_support::first_frame::camera_and_sprite_world;
use acacia_rendering_editor::viewport::test_support::first_frame::publish_green_sprite;
use acacia_rendering_editor::viewport::test_support::scene_view2d::capture_scene;
use acacia_rendering_editor::viewport::test_support::scene_view2d::far_camera2d_and_sprite_world;
use acacia_rendering_editor::viewport::test_support::scene_view2d::is_green;
use acacia_rendering_editor::viewport::test_support::scene_view2d::is_red;
use acacia_rendering_editor::viewport::test_support::scene_view2d::no_post_scene;
use acacia_rendering_editor::viewport::test_support::scene_view2d::pixels_where;
use acacia_rendering_editor::viewport::test_support::scene_view2d::scene_pixel;
use acacia_rendering_editor::viewport::test_support::scene_view2d::spawn_unlit_cube;
use acacia_rendering_editor::viewport::test_support::scene_view2d::square_and_background;
use acacia_rendering_editor::viewport::test_support::scene_view2d::write_manifest;

const RED: Color = Color::new(1.0, 0.0, 0.0, 1.0);

/// The 3D view draws the sprites its camera sees in the world, whatever an
/// authored Camera2D sees.
#[test]
fn the_3d_view_draws_the_sprites_it_sees_while_a_camera2d_is_active() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    let sprite_id = publish_green_sprite(project.path());
    let mut renderer = ViewportRenderer::new(64, 64);
    if !gpu_ready_or_skip(renderer.gpu_ready()) {
        return;
    }
    acacia_editor_host::viewport_startup::configure_viewport_project_assets(&mut renderer, project.path()).unwrap();
    renderer.set_view_mode(ViewportViewMode::D3);
    renderer.set_world(&far_camera2d_and_sprite_world(sprite_id)).unwrap();

    let pixels = renderer
        .capture_frame(
            ViewportSurfaceKind::EditorWorld,
            acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();

    // The editor camera looks at the origin, where the square fills much of
    // the view.
    let (green, _) = pixels_where(&pixels, 64, is_green);
    assert!(
        green > 64 * 64 / 10,
        "the square at the origin should fill much of the view, but {green} pixels are green"
    );
}

/// The 2D view draws the 3D world through a camera matched to it, then the
/// 2D layer over it.
#[test]
fn the_2d_view_draws_the_3d_world_under_the_2d_layer() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    let sprite_id = publish_green_sprite(project.path());
    let mut renderer = ViewportRenderer::new(64, 64);
    if !gpu_ready_or_skip(renderer.gpu_ready()) {
        return;
    }
    acacia_editor_host::viewport_startup::configure_viewport_project_assets(&mut renderer, project.path()).unwrap();
    renderer.set_world(&camera_and_sprite_world(sprite_id)).unwrap();
    renderer.set_view_mode(ViewportViewMode::D2);
    spawn_unlit_cube(&mut renderer, 0.32, RED);

    let pixels = renderer
        .capture_frame(
            ViewportSurfaceKind::EditorWorld,
            acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();

    // At zoom 1 and 100 pixels per unit the view spans 0.64 units: the cube
    // spans 16..48 each way, and the square x 40..56 and, with +y up, rows
    // 8..24, over the cube's top-right corner. The Camera2D at the origin
    // draws a 24px camera icon covering 97 pixels inside the cube's bounds.
    assert_eq!(
        pixels_where(&pixels, 64, is_green),
        (16 * 16, (40, 8, 56, 24)),
        "the 2D layer should draw over the 3D world"
    );
    assert_eq!(
        pixels_where(&pixels, 64, is_red),
        (32 * 32 - 8 * 8 - 97, (16, 16, 48, 48)),
        "the 2D view should show the 3D world it covers"
    );
}

/// A 2D player without post effects, and a 3D chain's Camera2D layer, draw
/// the 2D layer over what the tone map wrote, as the scene view does.
#[test]
fn other_projects_draw_their_2d_layer_over_the_tone_map() {
    crate::initialize_editor_registry();
    for packages in [
        &["acacia-rendering2d"][..],
        &["acacia-rendering2d", "acacia-rendering3d"][..],
    ] {
        let Some((square, _)) = square_and_background(packages) else {
            return;
        };
        assert_eq!(square, [0, 255, 0, 255], "the square of {packages:?}");
    }
}

/// The 2D view shows an authored Camera2D background as the sRGB color it is.
/// A mixed project clears its 3D camera to it, under the tone map, where a
/// cube in the same color draws the same pixel.
#[test]
fn the_2d_view_shows_a_camera2d_background_in_its_color() {
    crate::initialize_editor_registry();
    let Some((project, mut renderer, over_blue)) = no_post_scene() else {
        return;
    };
    let mut tinted = over_blue.clone();
    *tinted
        .nodes
        .iter_mut()
        .find_map(|node| node.components.get_mut("Camera2D"))
        .unwrap() = toml::from_str(
        "Zoom = 1.0\nBackgroundR = 0.8\nBackgroundG = 0.4\nBackgroundB = 0.2\nBackgroundA = 1.0\nPriority = 0",
    )
    .unwrap();
    renderer.reload_world(&tinted).unwrap();
    let pixels = capture_scene(&mut renderer, ViewportSurfaceKind::EditorWorld);
    assert_eq!(scene_pixel(&pixels, 8, 56), [204, 102, 51, 255]);

    write_manifest(project.path(), &["acacia-rendering2d", "acacia-rendering3d"]);
    acacia_editor_host::viewport_startup::configure_viewport_project_assets(&mut renderer, project.path()).unwrap();
    // The cube spans 16..48 each way.
    spawn_unlit_cube(&mut renderer, 0.32, Color::new(0.8, 0.4, 0.2, 1.0));
    renderer.reload_world(&over_blue).unwrap();
    let pixels = capture_scene(&mut renderer, ViewportSurfaceKind::EditorWorld);
    let (cube, blue) = (scene_pixel(&pixels, 20, 44), scene_pixel(&pixels, 8, 56));
    assert_ne!(cube, blue, "the cube draws over the background");
    renderer.reload_world(&tinted).unwrap();
    let pixels = capture_scene(&mut renderer, ViewportSurfaceKind::EditorWorld);
    assert_eq!(scene_pixel(&pixels, 8, 56), cube);
}

#[test]
fn a_no_post_scene_view_switches_compositions_with_its_view_and_project() {
    crate::initialize_editor_registry();
    let Some((project, mut renderer, world)) = no_post_scene() else {
        return;
    };
    spawn_unlit_cube(&mut renderer, 0.32, RED);
    let direct = |renderer: &mut ViewportRenderer| {
        let pixels = capture_scene(renderer, ViewportSurfaceKind::EditorWorld);
        assert_eq!(scene_pixel(&pixels, 48, 16), [0, 255, 0, 255]);
        assert_eq!(scene_pixel(&pixels, 8, 56), [0, 0, 255, 255]);
        assert_eq!(pixels_where(&pixels, 64, is_red).0, 0);
    };
    direct(&mut renderer);
    renderer.set_view_mode(ViewportViewMode::D3);
    let pixels = capture_scene(&mut renderer, ViewportSurfaceKind::EditorWorld);
    assert!(
        pixels_where(&pixels, 64, is_red).0 > 10,
        "the 3D view must keep its mesh pipeline"
    );
    renderer.set_view_mode(ViewportViewMode::D2);
    direct(&mut renderer);
    renderer.reload_runtime_world(&world).unwrap();
    let pixels = capture_scene(&mut renderer, ViewportSurfaceKind::RuntimeGameView);
    assert_eq!(scene_pixel(&pixels, 48, 16), [0, 255, 0, 255]);
    assert_eq!(scene_pixel(&pixels, 8, 56), [0, 0, 255, 255]);
    write_manifest(project.path(), &["acacia-rendering2d", "acacia-rendering3d"]);
    acacia_editor_host::viewport_startup::configure_viewport_project_assets(&mut renderer, project.path()).unwrap();
    let pixels = capture_scene(&mut renderer, ViewportSurfaceKind::EditorWorld);
    assert!(
        pixels_where(&pixels, 64, is_red).0 > 10,
        "a mixed project's 2D view must retain its meshes"
    );
    write_manifest(project.path(), &["acacia-rendering2d"]);
    acacia_editor_host::viewport_startup::configure_viewport_project_assets(&mut renderer, project.path()).unwrap();
    direct(&mut renderer);
}

#[test]
fn a_2d_view_draws_transform_gizmo_and_2d_handles_in_direct_and_mixed_projects() {
    use acacia_core::GizmoTool;
    use acacia_editor_host::world_view::ToolHandleOverlayVisual;
    use acacia_editor_protocol::viewport::{GizmoMarkerShape, ToolHandle};

    crate::initialize_editor_registry();
    let Some((project, mut renderer, mut world)) = no_post_scene() else {
        return;
    };
    world.nodes[1].transform_2d.as_mut().unwrap().position = [-0.16, -0.16];
    let sprite_id = world.nodes[1].id.to_string();
    renderer.reload_world(&world).unwrap();
    renderer.set_selection(&[sprite_id]);
    renderer.set_gizmo_tool(GizmoTool::Move);
    renderer.set_tool_handles(
        vec![
            ToolHandle::free_move_2d(1, [0.16, 0.16])
                .with_size_px(10.0)
                .with_shape(GizmoMarkerShape::Square)
                .with_color([1.0, 1.0, 0.0, 1.0]),
        ],
        ToolHandleOverlayVisual::default(),
    );

    let is_axis_x = |px: [u8; 4]| px[0] > 180 && px[1] < 140 && px[2] < 140;
    let is_axis_y = |px: [u8; 4]| px[1] > 160 && px[1] > px[0].saturating_add(40);
    let is_yellow = |px: [u8; 4]| px[0] > 200 && px[1] > 200 && px[2] < 60;

    let assert_gizmo_drawn = |renderer: &mut ViewportRenderer, label: &str| {
        renderer.set_gizmo_visible(false);
        let hidden = capture_scene(renderer, ViewportSurfaceKind::EditorWorld);
        let hidden_x = scene_pixel(&hidden, 44, 48);
        assert!(
            !is_axis_x(hidden_x),
            "{label}: X axis pixel at (44, 48) must be background when gizmo is hidden, got {hidden_x:?}"
        );

        renderer.set_gizmo_visible(true);
        let visible = capture_scene(renderer, ViewportSurfaceKind::EditorWorld);
        let axis_x_px = scene_pixel(&visible, 44, 48);
        assert!(
            is_axis_x(axis_x_px),
            "{label}: 2D transform gizmo X axis must draw at (44, 48), got {axis_x_px:?}"
        );
        let axis_y_px = scene_pixel(&visible, 16, 20);
        assert!(
            is_axis_y(axis_y_px),
            "{label}: 2D transform gizmo Y axis must draw at (16, 20), got {axis_y_px:?}"
        );
        let handle_px = scene_pixel(&visible, 48, 16);
        assert!(
            is_yellow(handle_px),
            "{label}: 2D declarative tool handle must draw at (48, 16), got {handle_px:?}"
        );
    };

    assert_gizmo_drawn(&mut renderer, "direct 2D-only project");

    write_manifest(project.path(), &["acacia-rendering2d", "acacia-rendering3d"]);
    acacia_editor_host::viewport_startup::configure_viewport_project_assets(&mut renderer, project.path()).unwrap();
    assert_gizmo_drawn(&mut renderer, "mixed 2D+3D project");
}

#[test]
fn a_2d_view_draws_overlay_gizmos2d_labels_in_direct_and_mixed_projects() {
    crate::initialize_editor_registry();
    let Some((project, mut renderer, _)) = no_post_scene() else {
        return;
    };
    renderer
        .app
        .add_exclusive_system_to_set(acacia_ecs::Phase::PreRender, "Test2DOverlayLabel", |world| {
            let mut gizmos = world.resource_mut::<acacia_gizmos::Gizmos2D>();
            let mut overlay = gizmos.with_depth_mode(acacia_gizmos::GizmoDepthMode::Overlay);
            overlay.label(
                glam::Vec2::new(0.16, 0.16),
                "HI",
                acacia_core::Color::new(1.0, 1.0, 0.0, 1.0),
                14.0,
            );
        });
    renderer.app.schedule.configure_set_order(
        acacia_ecs::Phase::PreRender,
        "Test2DOverlayLabel",
        acacia_gizmos::COLLECT_GIZMOS_SET,
    );

    let count_yellow = |pixels: &[u8]| {
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] > 120 && px[1] > 180 && px[2] < 80)
            .count()
    };

    let direct_pixels = capture_scene(&mut renderer, ViewportSurfaceKind::EditorWorld);
    let direct_yellow = count_yellow(&direct_pixels);
    assert!(
        direct_yellow > 10,
        "direct 2D-only project must draw Overlay Gizmos2D label over sprite (got {direct_yellow} yellow pixels)"
    );

    write_manifest(project.path(), &["acacia-rendering2d", "acacia-rendering3d"]);
    acacia_editor_host::viewport_startup::configure_viewport_project_assets(&mut renderer, project.path()).unwrap();
    let mixed_pixels = capture_scene(&mut renderer, ViewportSurfaceKind::EditorWorld);
    let mixed_yellow = count_yellow(&mixed_pixels);
    assert!(
        mixed_yellow > 10,
        "mixed 2D+3D project in 2D view must draw Overlay Gizmos2D label over sprite (got {mixed_yellow} yellow pixels)"
    );
}

#[test]
fn a_2d_view_of_a_mixed_project_draws_default_depth_mode_gizmos2d_lines() {
    crate::initialize_editor_registry();
    let Some((project, mut renderer, _)) = no_post_scene() else {
        return;
    };
    renderer
        .app
        .add_exclusive_system_to_set(acacia_ecs::Phase::PreRender, "Test2DDefaultLine", |world| {
            let mut gizmos = world.resource_mut::<acacia_gizmos::Gizmos2D>();
            gizmos.line(
                glam::Vec2::new(0.08, 0.16),
                glam::Vec2::new(0.24, 0.16),
                Color::new(1.0, 1.0, 0.0, 1.0),
            );
        });
    renderer.app.schedule.configure_set_order(
        acacia_ecs::Phase::PreRender,
        "Test2DDefaultLine",
        acacia_gizmos::COLLECT_GIZMOS_SET,
    );
    let is_yellow = |px: [u8; 4]| px[0] > 200 && px[1] > 200 && px[2] < 60;

    let direct_pixels = capture_scene(&mut renderer, ViewportSurfaceKind::EditorWorld);
    let direct_px = scene_pixel(&direct_pixels, 48, 16);
    assert!(
        is_yellow(direct_px),
        "direct 2D-only project must draw default-mode Gizmos2D line at (48, 16), got {direct_px:?}"
    );

    write_manifest(project.path(), &["acacia-rendering2d", "acacia-rendering3d"]);
    acacia_editor_host::viewport_startup::configure_viewport_project_assets(&mut renderer, project.path()).unwrap();
    let mixed_pixels = capture_scene(&mut renderer, ViewportSurfaceKind::EditorWorld);
    let mixed_px = scene_pixel(&mixed_pixels, 48, 16);
    assert!(
        is_yellow(mixed_px),
        "mixed 2D+3D project in 2D view must draw default-mode Gizmos2D line at (48, 16), got {mixed_px:?}"
    );
}

#[test]
fn the_3d_view_of_a_mixed_project_draws_no_gizmos2d_shapes() {
    crate::initialize_editor_registry();
    let capture_3d = |draw_gizmos2d: bool| -> Option<Vec<u8>> {
        let (project, mut renderer, _) = no_post_scene()?;
        write_manifest(project.path(), &["acacia-rendering2d", "acacia-rendering3d"]);
        acacia_editor_host::viewport_startup::configure_viewport_project_assets(&mut renderer, project.path()).unwrap();
        renderer.set_view_mode(ViewportViewMode::D3);
        if draw_gizmos2d {
            renderer.app.add_exclusive_system_to_set(
                acacia_ecs::Phase::PreRender,
                "Test3DViewIgnoresGizmos2D",
                |world| {
                    let mut gizmos = world.resource_mut::<acacia_gizmos::Gizmos2D>();
                    gizmos.marker(
                        glam::Vec2::ZERO,
                        24.0,
                        acacia_gizmos::GizmoMarkerShape::Square,
                        Color::new(1.0, 1.0, 0.0, 1.0),
                    );
                    let mut overlay = gizmos.with_depth_mode(acacia_gizmos::GizmoDepthMode::Overlay);
                    overlay.marker(
                        glam::Vec2::ZERO,
                        24.0,
                        acacia_gizmos::GizmoMarkerShape::Square,
                        Color::new(1.0, 1.0, 0.0, 1.0),
                    );
                    overlay.label(glam::Vec2::ZERO, "NO", Color::new(1.0, 1.0, 0.0, 1.0), 18.0);
                },
            );
            renderer.app.schedule.configure_set_order(
                acacia_ecs::Phase::PreRender,
                "Test3DViewIgnoresGizmos2D",
                acacia_gizmos::COLLECT_GIZMOS_SET,
            );
        }
        Some(capture_scene(&mut renderer, ViewportSurfaceKind::EditorWorld))
    };

    let Some(baseline) = capture_3d(false) else {
        return;
    };
    let with_gizmos2d = capture_3d(true).unwrap();
    assert_eq!(
        with_gizmos2d, baseline,
        "the editor 3D view of a mixed project must draw no Gizmos2D shapes or labels"
    );
}

#[cfg(feature = "editor-package-acacia-render2d")]
use super::gizmo_2d::{EDITOR_GIZMO_2D_X, EDITOR_GIZMO_2D_Y};
#[cfg(all(
    feature = "editor-package-acacia-render2d",
    feature = "editor-package-acacia-ui"
))]
use super::picking2d_geometry::canvas2d_world_hit;
#[cfg(feature = "editor-package-acacia-render2d")]
use super::picking2d_geometry::{sprite_world_hit, world_to_cell};
use super::*;
use acacia_core::AssetId;
#[cfg(feature = "editor-package-acacia-render2d")]
use acacia_ecs::GlobalTransform2D;
use acacia_ecs::GlobalTransform3D;
use acacia_loader::Handle;
use acacia_material::{MaterialStore, UnlitMaterial};
use acacia_mesh::{cube_mesh, encode_mesh, sphere_mesh, Mesh};
use acacia_node::{NodeData, NodeFile, NodeHeader};
use acacia_render::components::{MaterialId, MeshFilter, MeshRenderer};
use acacia_render::light::{DirectionalLight, PointLight};
use glam::{Quat, Vec3};
use uuid::Uuid;

use super::grid::{
    build_grid_mesh, EDITOR_GRID_AXIS_THICKNESS_MULTIPLIER, EDITOR_GRID_HALF_EXTENT,
    EDITOR_GRID_LINE_COUNT, EDITOR_GRID_LINE_THICKNESS, EDITOR_GRID_MINOR_COLOR,
    EDITOR_GRID_X_AXIS_COLOR, EDITOR_GRID_Z_AXIS_COLOR,
};

fn at(position: Vec3) -> GlobalTransform3D {
    GlobalTransform3D {
        position,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    }
}

fn test_world(nodes: Vec<NodeData>) -> NodeFile {
    NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: "World".to_string(),
            format_version: 1,
            settings: Default::default(),
        },
        nodes,
    }
}

fn node_2d(id: Uuid, position: [f32; 2]) -> NodeData {
    NodeData {
        id,
        name: "Node2D".to_string(),
        order: 0,
        parent: None,
        dimension: Some("2d".to_string()),
        transform_3d: None,
        transform_2d: Some(Transform2DData {
            position,
            rotation: 0.0,
            scale: [1.0, 1.0],
        }),
        components: toml::Table::new(),
        scripts: toml::Table::new(),
        instance: None,
        overrides: None,
    }
}

fn node_3d(id: Uuid, position: [f32; 3]) -> NodeData {
    NodeData {
        id,
        name: "Node3D".to_string(),
        order: 0,
        parent: None,
        dimension: Some("3d".to_string()),
        transform_3d: Some(Transform3DData {
            position,
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 1.0, 1.0],
        }),
        transform_2d: None,
        components: toml::Table::new(),
        scripts: toml::Table::new(),
        instance: None,
        overrides: None,
    }
}

#[test]
fn runtime_snapshot_updates_loaded_2d_transform_without_reloading_world() {
    let id = Uuid::new_v4();
    let authored = test_world(vec![node_2d(id, [0.0, 0.0])]);
    let live = test_world(vec![node_2d(id, [4.0, 5.0])]);
    let mut renderer = ViewportRenderer::new(64, 64);
    renderer.set_world(&authored).unwrap();
    let before_count = renderer.world_entity_count();

    renderer.apply_runtime_snapshot(&live, &[]).unwrap();

    assert_eq!(renderer.world_entity_count(), before_count);
    let entity = renderer.app.world.lookup_by_id(id).unwrap();
    let transform = renderer
        .app
        .world
        .get_component::<LocalTransform2D>(entity)
        .unwrap();
    assert_eq!(transform.position, Vec2::new(4.0, 5.0));
}

#[test]
fn runtime_snapshot_rejects_transform_dimension_mismatch() {
    let id = Uuid::new_v4();
    let authored = test_world(vec![node_3d(id, [0.0, 0.0, 0.0])]);
    let live = test_world(vec![node_2d(id, [4.0, 5.0])]);
    let mut renderer = ViewportRenderer::new(64, 64);
    renderer.set_world(&authored).unwrap();

    let err = renderer.apply_runtime_snapshot(&live, &[]).unwrap_err();

    assert!(
        err.contains("has a 2D transform"),
        "unexpected error: {err}"
    );
}

/// Regression coverage for dogfood E1 (gizmo staleness after an inspector
/// transform edit): `reload_world` -- the call `reflect_world_to_viewport`
/// makes after every inspector edit -- must leave the reloaded entity's
/// `GlobalTransform3D` resolvable immediately, with no engine tick in
/// between, so `update_gizmo` (which always runs pre-tick; see
/// `rendering.rs`) can place and re-enable the gizmo on the very next call.
/// Goes through the real `load_node_file_into_world_with_sources` path
/// (unlike `gizmo_hidden_until_selection_then_follows_the_node`, which
/// synthesizes `GlobalTransform3D` directly via the `at`/`node_at` test
/// helpers and so never exercised this gap).
#[test]
fn gizmo_follows_the_node_immediately_after_a_reload_world_transform_edit() {
    let id = Uuid::new_v4();
    let before = test_world(vec![node_3d(id, [0.0, 0.0, 0.0])]);
    let after_edit = test_world(vec![node_3d(id, [2.5, 0.0, 0.0])]);

    let mut renderer = ViewportRenderer::new(256, 256);
    renderer.set_world(&before).unwrap();
    renderer.set_selection(Some(id.to_string()));
    renderer.update_gizmo();
    for &e in &renderer.gizmo_axes {
        assert!(
            renderer
                .app
                .world
                .get_component::<MeshRenderer>(e)
                .unwrap()
                .enabled,
            "gizmo should be visible for the initial selection"
        );
    }

    // Simulate the inspector committing a transform edit: the reflect path
    // reloads the whole world from the (now-edited) authoring document, then
    // draws the gizmo -- both on the same frame, with no engine tick between
    // them (`update_gizmo` always runs pre-tick; see `rendering.rs`).
    renderer.reload_world(&after_edit).unwrap();
    renderer.update_gizmo();

    for &e in &renderer.gizmo_axes {
        assert!(
            renderer
                .app
                .world
                .get_component::<MeshRenderer>(e)
                .unwrap()
                .enabled,
            "gizmo must stay visible immediately after a reload_world transform edit"
        );
    }
    let x_pos = renderer
        .app
        .world
        .get_component::<GlobalTransform3D>(renderer.gizmo_axes[0])
        .unwrap()
        .position;
    assert!(
        x_pos.x > 2.5,
        "X handle should sit past the edited node position, got {x_pos:?}"
    );
}

#[test]
fn debug_magenta_frame_detection_requires_nearly_full_frame() {
    let magenta = [255u8, 0, 255, 255].repeat(100);
    assert!(is_debug_magenta_frame(&magenta));

    let mut mixed = magenta;
    for px in mixed.chunks_exact_mut(4).take(4) {
        px.copy_from_slice(&[0, 0, 0, 255]);
    }
    assert!(!is_debug_magenta_frame(&mixed));
}

#[test]
fn debug_magenta_contamination_rejects_partial_clear_leaks() {
    let mut pixels = [0u8, 0, 0, 255].repeat(100);
    for px in pixels.chunks_exact_mut(4).take(5) {
        px.copy_from_slice(&[255, 0, 255, 255]);
    }
    assert!(is_debug_magenta_contaminated(&pixels));

    let mut small = [0u8, 0, 0, 255].repeat(100);
    for px in small.chunks_exact_mut(4).take(4) {
        px.copy_from_slice(&[255, 0, 255, 255]);
    }
    assert!(!is_debug_magenta_contaminated(&small));
}

#[test]
fn transparent_frame_detection_rejects_uninitialized_readbacks() {
    let transparent = [0u8, 0, 0, 0].repeat(100);
    assert!(is_transparent_frame(&transparent));

    let mut visible = transparent;
    visible[3] = 255;
    assert!(!is_transparent_frame(&visible));
}

#[test]
fn restore_rgba_rect_replaces_only_protected_pixels() {
    let source = vec![
        1, 1, 1, 255, 2, 2, 2, 255, 3, 3, 3, 255, 4, 4, 4, 255, 5, 5, 5, 255, 6, 6, 6, 255, 7, 7,
        7, 255, 8, 8, 8, 255, 9, 9, 9, 255,
    ];
    let mut target = vec![0; source.len()];

    restore_rgba_rect(&source, &mut target, 3, 3, [1, 1, 2, 1]);

    assert_eq!(&target[0..16], &[0; 16]);
    assert_eq!(&target[16..24], &source[16..24]);
    assert_eq!(&target[24..], &[0; 12]);
}

#[test]
fn resize_display_syncs_runtime_window_and_sprite_sizes() {
    let mut r = ViewportRenderer::new(320, 180);

    r.resize_display(1280, 720, 2.0);

    assert_eq!(r.width(), 1280);
    assert_eq!(r.height(), 720);
    assert_eq!(r.scale_factor(), 2.0);
    assert_eq!(
        r.app.world.resource::<acacia_render2d::ScreenSize>(),
        &acacia_render2d::ScreenSize {
            width: 1280,
            height: 720,
        }
    );
    let window = r.app.world.resource::<WindowState>();
    assert_eq!(window.width, 1280);
    assert_eq!(window.height, 720);
    assert_eq!(window.scale_factor, 2.0);
    assert!(window.resized);
    let primary = r
        .app
        .world
        .resource::<Windows>()
        .primary()
        .expect("primary window state should exist");
    assert_eq!(primary.width, 1280);
    assert_eq!(primary.height, 720);
    assert_eq!(primary.scale_factor, 2.0);

    r.resize_display(1280, 720, 2.0);

    assert!(!r.app.world.resource::<WindowState>().resized);
    assert!(
        !r.app
            .world
            .resource::<Windows>()
            .primary()
            .expect("primary window state should exist")
            .resized
    );
}

#[test]
fn contain_rgba_nearest_pillarboxes_wide_targets() {
    let source = vec![1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255];
    let resized = contain_rgba_nearest(&source, 2, 2, 4, 2).expect("valid source");
    assert_eq!(
        resized,
        vec![
            0, 0, 0, 255, 1, 2, 3, 255, 4, 5, 6, 255, 0, 0, 0, 255, 0, 0, 0, 255, 7, 8, 9, 255, 10,
            11, 12, 255, 0, 0, 0, 255,
        ]
    );
}

#[test]
fn contain_rgba_nearest_letterboxes_tall_targets() {
    let source = vec![1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255];
    let resized = contain_rgba_nearest(&source, 2, 2, 2, 4).expect("valid source");
    assert_eq!(
        resized,
        vec![
            0, 0, 0, 255, 0, 0, 0, 255, 1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255,
            0, 0, 0, 255, 0, 0, 0, 255,
        ]
    );
}

#[test]
fn runtime_camera_status_reports_active_camera2d_transform_and_output() {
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
    r.app.world.add_component(
        entity,
        GlobalTransform2D {
            position: Vec2::new(12.5, -3.25),
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );

    let status = r.runtime_camera_status();

    assert!(status.contains("Camera2D"));
    assert!(status.contains("pos (12.50, -3.25)"));
    assert!(status.contains("priority 7"));
    assert!(status.contains("zoom 2.00"));
    assert!(status.contains("output 1280x720 (1.78:1)"));
}

#[test]
fn editor_camera2d_preserves_world_height_across_resize() {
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
    r.app.world.add_component(
        entity,
        GlobalTransform2D {
            position: Vec2::new(2.0, 3.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );

    r.configure_editor_camera_2d();
    let first = *r
        .app
        .world
        .get_component::<acacia_render2d::Camera2D>(r.editor_camera_2d)
        .expect("editor camera should exist");
    let first_transform = *r
        .app
        .world
        .get_component::<GlobalTransform2D>(r.editor_camera_2d)
        .expect("editor camera transform should exist");

    r.resize(1280, 1440);
    r.configure_editor_camera_2d();
    let resized = *r
        .app
        .world
        .get_component::<acacia_render2d::Camera2D>(r.editor_camera_2d)
        .expect("editor camera should exist after resize");
    let resized_transform = *r
        .app
        .world
        .get_component::<GlobalTransform2D>(r.editor_camera_2d)
        .expect("editor camera transform should exist after resize");

    assert_eq!(first_transform.position, Vec2::new(2.0, 3.0));
    assert_eq!(resized_transform.position, first_transform.position);
    assert!(first.enabled);
    assert!(resized.enabled);
    assert!((first.zoom - 2.0).abs() < 1.0e-4);
    assert!((resized.zoom - 4.0).abs() < 1.0e-4);

    let status = r.runtime_camera_status();
    assert!(status.contains("Camera2D"));
    assert!(status.contains("priority 7"));
    assert!(status.contains("zoom 2.00"));
}

#[test]
fn disabled_runtime_camera2d_still_keeps_viewport_2d() {
    let mut r = ViewportRenderer::new(1280, 720);
    let entity = r.app.world.spawn();
    r.app.world.add_component(
        entity,
        acacia_render2d::Camera2D {
            enabled: false,
            zoom: 2.0,
            priority: 7,
            ..Default::default()
        },
    );
    r.app
        .world
        .add_component(entity, GlobalTransform2D::identity());

    r.configure_editor_camera_2d();

    let editor_camera = r
        .app
        .world
        .get_component::<acacia_render2d::Camera2D>(r.editor_camera_2d)
        .expect("editor camera should exist");
    assert!(
        editor_camera.enabled,
        "Viewport should use its editor 2D camera even when the authored Camera2D is disabled"
    );
    assert!(
        r.runtime_camera_status()
            .contains("No enabled runtime camera"),
        "disabled Camera2D should only affect Game View runtime camera selection"
    );
}

/// INVARIANT (finding E18): a pure-3D scene with zero authored `Camera2D`
/// nodes must report zero, never one. The renderer always spawns its own
/// hidden `editor_camera_2d` helper (used for 2D viewport navigation
/// regardless of the authored scene's dimension); the Game View header's
/// camera census must exclude it, the same way it already excludes the
/// editor's 3D camera from `Camera3D` counts.
#[test]
fn runtime_camera_status_excludes_editor_camera_2d_from_camera2d_count() {
    let r = ViewportRenderer::new(1280, 720);

    let status = r.runtime_camera_status();

    assert!(
        status.contains("Camera2D 0"),
        "the editor's own hidden 2D navigation camera must not count toward \
         the authored Camera2D census: {status}"
    );
}

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn viewport_renderer_enables_screen_camera_authoring_preview() {
    let r = ViewportRenderer::new(1280, 720);

    assert!(r
        .app
        .world
        .get_resource::<acacia_ui_paint::UiScreenCameraAuthoringPreview>()
        .is_some());
}

#[cfg(all(
    feature = "editor-package-acacia-render2d",
    feature = "editor-package-acacia-ui"
))]
#[test]
fn viewport_renderer_screen_camera_preview_uses_explicit_target_size() {
    let mut r = ViewportRenderer::new(1280, 720);
    let camera = r.app.world.spawn();
    r.app.world.add_component(
        camera,
        acacia_render2d::Camera2D {
            priority: 7,
            ..Default::default()
        },
    );
    r.app
        .world
        .add_component(camera, GlobalTransform2D::identity());

    assert!(r.set_screen_camera_preview_target(960, 448, 1.0));
    assert!(!r.set_screen_camera_preview_target(960, 448, 1.0));
    assert!(r.set_screen_camera_preview_target(1280, 720, 1.0));
    assert!(r.set_screen_camera_preview_target(960, 448, 1.0));
    r.configure_editor_camera_2d();
    r.update_screen_camera_authoring_preview();

    let preview = r
        .app
        .world
        .get_resource::<acacia_ui_paint::UiScreenCameraAuthoringPreview>()
        .expect("preview resource should exist");
    let target = preview
        .target_for(Some(camera))
        .expect("camera target should be published");
    assert_eq!(target.target_size, [960, 448]);
    assert_eq!(target.target_scale_factor, 1.0);
    assert_eq!(target.rect[0], 160);
    assert!((target.rect[1] as i32 - 136).abs() <= 1);
    assert_eq!(target.rect[2], 960);
    assert!((target.rect[3] as i32 - 448).abs() <= 1);
    assert_ne!(target.rect, [0, 0, 1280, 720]);
}

#[cfg(all(
    feature = "editor-package-acacia-render2d",
    feature = "editor-package-acacia-ui"
))]
#[test]
fn screen_space_overlay_guide_uses_active_camera_preview_rect() {
    let mut r = ViewportRenderer::new(1280, 720);
    let camera = r.app.world.spawn();
    r.app.world.add_component(
        camera,
        acacia_render2d::Camera2D {
            priority: 7,
            ..Default::default()
        },
    );
    r.app
        .world
        .add_component(camera, GlobalTransform2D::identity());

    assert!(r.set_screen_camera_preview_target(960, 448, 1.0));
    r.configure_editor_camera_2d();

    let canvas = screen_space_canvas(Handle::<acacia_ui::UIDocument>::new(AssetId::new()));
    assert_eq!(
        r.screen_canvas_authoring_rect(&canvas),
        r.screen_camera_authoring_preview_rect()
            .map(|(_, rect)| rect)
    );
    assert_ne!(
        r.screen_canvas_authoring_rect(&canvas),
        r.viewport_authoring_frame_rect()
    );
}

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
        acacia_render2d::SpriteRenderer2D::new(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)));
    spawn_sprite_node(&mut r, "sprite", Vec2::ZERO, renderer);
    r.set_selection(Some("sprite".to_string()));
    r.configure_editor_camera_2d();

    let frame = r.presentable_frame();
    assert!(
        frame.chunks_exact(4).any(|px| px == EDITOR_GIZMO_2D_X),
        "2D selected node should draw the red X gizmo axis"
    );
    assert!(
        frame.chunks_exact(4).any(|px| px == EDITOR_GIZMO_2D_Y),
        "2D selected node should draw the green Y gizmo axis"
    );
}

#[test]
fn editor_2d_grid_draws_world_axes() {
    let width = 5;
    let height = 5;
    let mut frame = vec![0_u8; width * height * 4];
    for pixel in frame.chunks_exact_mut(4) {
        pixel[3] = 255;
    }
    draw_editor_2d_grid(
        &mut frame,
        width as u32,
        height as u32,
        acacia_render2d::Rect2::new(Vec2::splat(-2.0), Vec2::splat(2.0)),
    );

    let axis_intersection = ((3 * width + 3) * 4) as usize;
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

#[test]
fn viewport_defaults_to_2d_for_2d_only_loaded_world_until_user_selects_mode() {
    let mut r = ViewportRenderer::new(1280, 720);
    let mut camera_node = node_2d(Uuid::new_v4(), [0.0, 0.0]);
    camera_node.components.insert(
        "Camera2D".to_string(),
        toml::Value::Table(toml::Table::new()),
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
fn draw_screen_rect_marks_the_requested_edges() {
    let width = 8;
    let height = 8;
    let mut frame = vec![0_u8; width * height * 4];
    for pixel in frame.chunks_exact_mut(4) {
        pixel[3] = 255;
    }

    draw_screen_rect(
        &mut frame,
        width as u32,
        height as u32,
        1,
        2,
        4,
        3,
        [255, 0, 0, 255],
    );

    let top_left = ((2 * width + 1) * 4) as usize;
    let bottom_right = ((5 * width + 5) * 4) as usize;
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
    assert!(ray_aabb(
        Vec3::new(0.0, 0.0, -5.0),
        Vec3::X,
        Vec3::splat(-1.0),
        Vec3::splat(1.0),
    )
    .is_none());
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
    let projection = Mat4::perspective_rh(std::f32::consts::FRAC_PI_4, 1.0, 0.1, 1000.0);
    let (origin, dir) = camera_ray_through_pixel(&eye, projection, 256.0, 256.0, 128.0, 128.0);
    assert!((origin - eye.position).length() < 1e-5);
    assert!(
        dir.z > 0.99,
        "center ray should point along +Z, got {dir:?}"
    );
    assert!(ray_aabb_world(origin, dir, [-0.5; 3], [0.5; 3], &at(Vec3::ZERO)).is_some());
}

#[test]
fn camera_ray_top_pixel_tilts_upward() {
    let eye = at(Vec3::new(0.0, 0.0, -5.0));
    let projection = Mat4::perspective_rh(std::f32::consts::FRAC_PI_4, 1.0, 0.1, 1000.0);
    let (_, dir) = camera_ray_through_pixel(&eye, projection, 256.0, 256.0, 128.0, 10.0);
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
        MeshFilter {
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
    r.app.world.add_component(entity, PointLight::default());

    let frame = r.presentable_frame();
    assert!(
        frame.chunks_exact(4).any(|px| px[0] != 0 || px[1] != 0 || px[2] != 0),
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
        .add_component(entity, DirectionalLight::default());

    let frame = r.presentable_frame();
    assert!(
        frame.chunks_exact(4).any(|px| px[0] != 0 || px[1] != 0 || px[2] != 0),
        "adding a DirectionalLight3D should paint a visible guide marker over the opaque-black base frame"
    );
}

#[test]
fn set_world_loads_real_meshes_from_the_import_cache() {
    // End-to-end: a world node referencing a mesh asset whose ACM bytes sit in
    // the import cache must hydrate the real geometry.
    let dir = tempfile::tempdir().unwrap();
    let mesh_id = AssetId::new();
    let sphere = sphere_mesh(32, 16);
    let expected = sphere.positions.len();
    std::fs::write(
        dir.path().join(format!("{mesh_id}.bin")),
        encode_mesh(&sphere),
    )
    .unwrap();

    // Author one node with a MeshFilter3D pointing at that asset.
    let mut mesh_fields = toml::Table::new();
    mesh_fields.insert("Mesh".to_string(), toml::Value::String(mesh_id.to_string()));
    let mut components = toml::Table::new();
    components.insert("MeshFilter3D".to_string(), toml::Value::Table(mesh_fields));
    let world = NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: "World".to_string(),
            format_version: 1,
            settings: Default::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::new_v4(),
            name: "Cube".to_string(),
            order: 0,
            parent: None,
            dimension: Some("3d".to_string()),
            transform_3d: Some(Default::default()),
            transform_2d: None,
            components,
            scripts: toml::Table::new(),
            instance: None,
            overrides: None,
        }],
    };

    let mut renderer = ViewportRenderer::new(64, 64);
    renderer.set_mesh_cache_dir(dir.path().to_path_buf());
    renderer.set_world(&world).unwrap();

    let loaded: Vec<usize> = renderer
        .app
        .world
        .iter_all_instances::<MeshFilter>()
        .iter()
        .filter_map(|(_, filter)| filter.mesh.get().map(|mesh| mesh.positions.len()))
        .collect();
    assert!(
        loaded.contains(&expected),
        "expected the real {expected}-vertex sphere to load, got {loaded:?}"
    );
}

/// A scaffold-style untextured unlit material, the shape `default.acaciadata`
/// carries.
const DEFAULT_UNLIT_ACACIADATA: &str = "type = \"acacia.material.unlit\"\n\n\
         base_color = [1.0, 1.0, 1.0, 1.0]\n\
         alpha_mode = \"opaque\"\n";

/// Author a one-node world whose `MeshRenderer3D` references `material_id`.
fn world_with_material_renderer(material_id: AssetId) -> NodeFile {
    let mut renderer_fields = toml::Table::new();
    renderer_fields.insert(
        "Material".to_string(),
        toml::Value::String(material_id.to_string()),
    );
    let mut components = toml::Table::new();
    components.insert(
        "MeshRenderer3D".to_string(),
        toml::Value::Table(renderer_fields),
    );
    NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: "World".to_string(),
            format_version: 1,
            settings: Default::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::new_v4(),
            name: "Cube".to_string(),
            order: 0,
            parent: None,
            dimension: Some("3d".to_string()),
            transform_3d: Some(Default::default()),
            transform_2d: None,
            components,
            scripts: toml::Table::new(),
            instance: None,
            overrides: None,
        }],
    }
}

#[test]
fn set_world_hydrates_materials_from_the_import_cache() {
    // A material whose `.acaciadata` bytes sit in the import cache must reach
    // the `MaterialStore` without any built runtime catalog.
    let dir = tempfile::tempdir().unwrap();
    let material_id = AssetId::new();
    std::fs::write(
        dir.path().join(format!("{material_id}.bin")),
        DEFAULT_UNLIT_ACACIADATA,
    )
    .unwrap();

    let world = world_with_material_renderer(material_id);

    let mut renderer = ViewportRenderer::new(64, 64);
    renderer.set_mesh_cache_dir(dir.path().to_path_buf());
    renderer.set_world(&world).unwrap();

    let store = renderer
        .app
        .world
        .get_resource::<MaterialStore>()
        .expect("editor viewport registers a MaterialStore");
    assert!(
        store.contains(MaterialId(material_id)),
        "material should hydrate from the import cache"
    );
    let material = store
        .get::<UnlitMaterial>(MaterialId(material_id))
        .expect("default.acaciadata routes to the unlit draw list");
    assert_eq!(material.base_color, [1.0, 1.0, 1.0, 1.0]);
}

#[test]
fn set_world_hydrates_materials_from_the_registry_when_absent_from_cache() {
    // With the material missing from the import cache, the project's
    // `assets.registry` source path must still resolve the bytes.
    let project = tempfile::tempdir().unwrap();
    let cache = project.path().join(".acacia-cache/imports/desktop");
    std::fs::create_dir_all(&cache).unwrap();

    let material_id = AssetId::new();
    let material_rel = "assets/materials/default.acaciadata";
    let material_abs = project.path().join(material_rel);
    std::fs::create_dir_all(material_abs.parent().unwrap()).unwrap();
    std::fs::write(&material_abs, DEFAULT_UNLIT_ACACIADATA).unwrap();

    let registry = format!("[[assets]]\nid = \"{material_id}\"\npath = \"{material_rel}\"\n");
    std::fs::write(project.path().join("assets.registry"), registry).unwrap();

    // The cache directory is empty, so resolution must fall through to the
    // registry source path.
    let world = world_with_material_renderer(material_id);

    let mut renderer = ViewportRenderer::new(64, 64);
    renderer.set_mesh_cache_dir(cache);
    renderer.set_project_root(project.path().to_path_buf());
    renderer.set_world(&world).unwrap();

    let store = renderer
        .app
        .world
        .get_resource::<MaterialStore>()
        .expect("editor viewport registers a MaterialStore");
    assert!(
        store.contains(MaterialId(material_id)),
        "material should hydrate from the registry source path"
    );
    assert!(store
        .get::<UnlitMaterial>(MaterialId(material_id))
        .is_some());
}

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn registry_html_source_resolves_asset_root_relative_paths() {
    let project = tempfile::tempdir().unwrap();
    let document_id = AssetId::new();
    let document_rel = "ui/hud.html";
    let document_abs = project.path().join("assets").join(document_rel);
    std::fs::create_dir_all(document_abs.parent().unwrap()).unwrap();
    std::fs::write(&document_abs, b"<html><body>source html</body></html>").unwrap();

    let registry = format!("[[assets]]\nid = \"{document_id}\"\npath = \"{document_rel}\"\n");
    std::fs::write(project.path().join("assets.registry"), registry).unwrap();

    let bytes = read_html_source_from_registry(project.path(), document_id)
        .expect("asset-root-relative UIDocument source should resolve under assets/");
    assert_eq!(bytes, b"<html><body>source html</body></html>");
}

/// Register a selectable world node at `pos` with the given node id.
fn node_at(renderer: &mut ViewportRenderer, id: &str, pos: Vec3) -> Entity {
    let entity = renderer.app.world.spawn();
    renderer.app.world.add_component(entity, at(pos));
    renderer.entity_to_node.insert(entity, id.to_string());
    entity
}

fn identity_transform() -> TransformValues {
    TransformValues {
        position: [0.0; 3],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0; 3],
    }
}

#[test]
fn gizmo_drag_math_is_split_from_renderer_gizmo_module() {
    let gizmo_src = include_str!("gizmo.rs");
    let drag_src = include_str!("gizmo_drag.rs");

    for token in [
        "project_mouse_onto_axis",
        "project_mouse_onto_plane",
        "fn angle_in_plane",
    ] {
        assert!(drag_src.contains(token), "gizmo_drag must own `{token}`");
        assert!(
            !gizmo_src.contains(token),
            "renderer gizmo module must not own `{token}`"
        );
    }
    assert!(
        gizmo_src.contains("GizmoDrag::begin"),
        "renderer gizmo module should delegate drag creation"
    );
}

#[cfg(feature = "editor-package-acacia-render2d")]
#[test]
fn gizmo_2d_drawing_is_split_from_renderer_gizmo_module() {
    let gizmo_src = include_str!("gizmo.rs");
    let gizmo_2d_src = include_str!("gizmo_2d.rs");

    assert!(
        !gizmo_src.contains("pub(super) fn draw_2d_gizmo("),
        "renderer gizmo module must not own 2D overlay drawing"
    );
    assert!(
        gizmo_2d_src.contains("pub(super) fn draw_2d_gizmo("),
        "2D gizmo module must own 2D overlay drawing"
    );
    assert!(
        gizmo_2d_src.contains("EDITOR_GIZMO_2D_X"),
        "2D gizmo module must own 2D overlay colors"
    );
}

#[cfg(feature = "editor-package-acacia-render2d")]
#[test]
fn picking2d_geometry_is_split_from_picker_orchestration() {
    let picking_src = include_str!("picking2d.rs");
    let geometry_src = include_str!("picking2d_geometry.rs");

    assert!(
        !picking_src.contains("pub(super) fn world_to_cell("),
        "2D picker orchestration must not own tilemap world-to-cell geometry"
    );
    assert!(
        geometry_src.contains("pub(super) fn world_to_cell("),
        "2D picking geometry module must own tilemap world-to-cell geometry"
    );
    assert!(
        geometry_src.contains("pub(super) fn sprite_world_hit("),
        "2D picking geometry module must own sprite hit-test geometry"
    );
}

#[test]
fn gizmo_hidden_until_selection_then_follows_the_node() {
    let mut r = ViewportRenderer::new(256, 256);
    r.update_gizmo();
    for &e in &r.gizmo_axes {
        assert!(
            !r.app
                .world
                .get_component::<MeshRenderer>(e)
                .unwrap()
                .enabled
        );
    }

    node_at(&mut r, "n", Vec3::new(2.0, 0.0, 0.0));
    r.set_selection(Some("n".to_string()));
    r.update_gizmo();
    for &e in &r.gizmo_axes {
        assert!(
            r.app
                .world
                .get_component::<MeshRenderer>(e)
                .unwrap()
                .enabled
        );
    }
    // The X handle extends out along +X from the node it follows.
    let x_pos = r
        .app
        .world
        .get_component::<GlobalTransform3D>(r.gizmo_axes[0])
        .unwrap()
        .position;
    assert!(
        x_pos.x > 2.0,
        "X handle should sit past the node, got {x_pos:?}"
    );
}

/// A selected general node carries no transform of any kind, so the gizmo
/// draws nothing (no draw-at-origin), hit-tests/drags no-op, and frame-selected
/// returns false — the signal the shell uses to fall back to a dimensional
/// ancestor. See `V1 node-dimensionality invariant` ("Editor behavior").
#[test]
fn general_node_draws_no_gizmo_and_frames_false() {
    let mut r = ViewportRenderer::new(256, 256);
    // A general-node entity is mapped for picking but has no transform.
    let entity = r.app.world.spawn();
    r.entity_to_node.insert(entity, "logic".to_string());
    r.set_selection(Some("logic".to_string()));

    r.update_gizmo();
    for &e in &r.gizmo_axes {
        assert!(
            !r.app
                .world
                .get_component::<MeshRenderer>(e)
                .unwrap()
                .enabled,
            "the gizmo must not draw for a transform-less general node"
        );
    }
    assert_eq!(
        r.gizmo_axis_at(128.0, 128.0),
        GizmoAxis::None,
        "no gizmo handle is hit-testable on a general node"
    );
    assert!(
        !r.try_begin_gizmo_drag(128.0, 128.0, identity_transform()),
        "a general node starts no gizmo drag"
    );
    assert!(
        !r.frame_selected(),
        "frame_selected returns false on a general node (no transform to frame)"
    );
}

#[test]
fn select_tool_hides_the_gizmo_and_refuses_grabs() {
    let mut r = ViewportRenderer::new(256, 256);
    node_at(&mut r, "n", Vec3::new(2.0, 0.0, 0.0));
    r.set_selection(Some("n".to_string()));

    // Move tool (default): gizmo shows and the X handle is grabbable.
    r.update_gizmo();
    assert!(r.gizmo_visible);
    for &e in &r.gizmo_axes {
        assert!(
            r.app
                .world
                .get_component::<MeshRenderer>(e)
                .unwrap()
                .enabled
        );
    }

    // Select tool: gizmo hides even with a live selection, and a grab where
    // the X handle was now misses (so the click falls through to picking).
    r.set_gizmo_visible(false);
    r.update_gizmo();
    assert!(!r.gizmo_visible);
    for &e in &r.gizmo_axes {
        assert!(
            !r.app
                .world
                .get_component::<MeshRenderer>(e)
                .unwrap()
                .enabled
        );
    }
    assert!(
        !r.try_begin_gizmo_drag(128.0, 128.0, identity_transform()),
        "Select tool must not start a gizmo drag"
    );
}

#[test]
fn gizmo_move_drag_is_identity_at_start_and_axis_constrained() {
    let mut r = ViewportRenderer::new(256, 256);
    node_at(&mut r, "n", Vec3::ZERO);
    r.set_selection(Some("n".to_string()));
    r.set_gizmo_tool(GizmoTool::Move);

    assert!(r.begin_gizmo_drag(GizmoAxis::X, 128.0, 128.0, identity_transform()));
    // Dragging back to the start pixel reproduces the start transform.
    let same = r.gizmo_drag_to(128.0, 128.0).unwrap();
    assert!(same.position[0].abs() < 1e-3);
    // Translation is constrained to the grabbed axis: Y and Z never move.
    let moved = r.gizmo_drag_to(180.0, 110.0).unwrap();
    assert_eq!(moved.position[1], 0.0);
    assert_eq!(moved.position[2], 0.0);
}

#[test]
fn gizmo_scale_and_rotate_are_identity_at_start() {
    let mut r = ViewportRenderer::new(256, 256);
    node_at(&mut r, "n", Vec3::ZERO);
    r.set_selection(Some("n".to_string()));

    r.set_gizmo_tool(GizmoTool::Scale);
    assert!(r.begin_gizmo_drag(GizmoAxis::Y, 128.0, 128.0, identity_transform()));
    let scaled = r.gizmo_drag_to(128.0, 128.0).unwrap();
    assert!((scaled.scale[1] - 1.0).abs() < 1e-3);
    r.end_gizmo_drag();

    r.set_gizmo_tool(GizmoTool::Rotate);
    assert!(r.begin_gizmo_drag(GizmoAxis::Z, 128.0, 128.0, identity_transform()));
    let rotated = r.gizmo_drag_to(128.0, 128.0).unwrap();
    assert!((rotated.rotation[3].abs() - 1.0).abs() < 1e-3);
}

#[test]
fn gizmo_axis_is_none_without_a_selection() {
    let r = ViewportRenderer::new(256, 256);
    assert_eq!(r.gizmo_axis_at(128.0, 128.0), GizmoAxis::None);
}

#[test]
fn ground_grid_is_built_and_always_visible() {
    let grid = build_grid_mesh(
        EDITOR_GRID_HALF_EXTENT,
        EDITOR_GRID_LINE_COUNT,
        EDITOR_GRID_LINE_THICKNESS,
    );
    let unit = cube_mesh();
    let bar_count = (EDITOR_GRID_LINE_COUNT * 4 + 2) as usize;
    let axis_thickness = EDITOR_GRID_LINE_THICKNESS * EDITOR_GRID_AXIS_THICKNESS_MULTIPLIER;
    assert_eq!(grid.positions.len(), bar_count * unit.positions.len());
    assert_eq!(grid.colors.len(), grid.positions.len());
    assert_eq!(grid.indices.len(), bar_count * unit.indices.len());
    assert_eq!(
        grid.bounds.min,
        [
            -EDITOR_GRID_HALF_EXTENT,
            -axis_thickness,
            -EDITOR_GRID_HALF_EXTENT
        ]
    );
    assert_eq!(
        grid.bounds.max,
        [
            EDITOR_GRID_HALF_EXTENT,
            axis_thickness,
            EDITOR_GRID_HALF_EXTENT
        ]
    );
    assert!(grid.colors.contains(&EDITOR_GRID_MINOR_COLOR));
    assert!(grid.colors.contains(&EDITOR_GRID_X_AXIS_COLOR));
    assert!(grid.colors.contains(&EDITOR_GRID_Z_AXIS_COLOR));

    let r = ViewportRenderer::new(64, 64);
    let carries_grid = r
        .app
        .world
        .get_component::<MeshFilter>(r.grid_entity)
        .and_then(|filter| filter.mesh.get())
        .is_some_and(|mesh| mesh.positions.len() == grid.positions.len());
    assert!(carries_grid, "grid entity should carry the grid mesh");
    assert!(
        r.app
            .world
            .get_component::<MeshRenderer>(r.grid_entity)
            .unwrap()
            .enabled,
        "grid is always visible"
    );
}

#[test]
fn grid_is_not_pickable() {
    // With only the grid present (no selectable nodes), a center click hits
    // nothing — the grid overlay is excluded from picking.
    let r = ViewportRenderer::new(256, 256);
    assert_eq!(r.pick_node_at(128.0, 128.0), None);
}

// --- 2D sprite/tilemap picking -----------------------------------------

/// Loaded `TextureAtlas` handle. Picking never touches the atlas, but
/// sprites need their `atlas` field resolvable for the render-parity skip
/// check to pass, and tilesets carry one too.
fn loaded_atlas_2d() -> Handle<acacia_render2d::TextureAtlas> {
    let atlas = acacia_render2d::TextureAtlas {
        width: 256,
        height: 256,
        ..Default::default()
    };
    let h = Handle::<acacia_render2d::TextureAtlas>::new(AssetId::new());
    h.set_loading();
    h.set_loaded(atlas);
    h
}

/// Loaded sprite handle: a `size_px` × `size_px` rect at the given `ppu`
/// and `pivot`. Built directly (no importer / import cache), the same way
/// `acacia-render2d`'s render tests do.
fn loaded_sprite_2d(size_px: f32, ppu: f32, pivot: Vec2) -> Handle<acacia_render2d::Sprite> {
    let sprite = acacia_render2d::Sprite::from_atlas(
        loaded_atlas_2d(),
        acacia_render2d::Rect2::new(Vec2::ZERO, Vec2::splat(size_px)),
        pivot,
        ppu,
    );
    let h = Handle::<acacia_render2d::Sprite>::new(AssetId::new());
    h.set_loading();
    h.set_loaded(sprite);
    h
}

/// Unloaded sprite handle: never resolves, so picking must skip it.
fn unloaded_sprite_2d() -> Handle<acacia_render2d::Sprite> {
    Handle::<acacia_render2d::Sprite>::new(AssetId::new())
}

/// Spawn a sprite node and register it for picking. Returns the node id.
fn spawn_sprite_node(
    r: &mut ViewportRenderer,
    id: &str,
    position: Vec2,
    renderer: acacia_render2d::SpriteRenderer2D,
) -> Entity {
    let entity = r.app.world.spawn();
    r.app.world.add_component(
        entity,
        GlobalTransform2D {
            position,
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );
    r.app.world.add_component(entity, renderer);
    r.entity_to_node.insert(entity, id.to_string());
    entity
}

/// Loaded tileset handle with the given pixel tile size. Tile defs are
/// irrelevant to whole-layer picking, so the list is empty.
fn loaded_tileset_2d(tile_size: glam::UVec2) -> Handle<acacia_tilemap::Tileset> {
    let tileset = acacia_tilemap::Tileset {
        atlas: loaded_atlas_2d(),
        tile_size,
        tiles: Vec::new(),
    };
    let h = Handle::<acacia_tilemap::Tileset>::new(AssetId::new());
    h.set_loading();
    h.set_loaded(tileset);
    h
}

#[cfg(feature = "editor-package-acacia-ui")]
fn world_space_canvas(
    placement: Entity,
    world_size: [f32; 2],
    sort_order: i32,
) -> acacia_ui::UICanvas {
    acacia_ui::UICanvas {
        document: Handle::<acacia_ui::UIDocument>::new(AssetId::new()),
        mode: acacia_ui::RenderMode::WorldSpace,
        scale_mode: acacia_ui::CanvasScaleMode::ConstantPixelSize,
        target_window: acacia_window::WindowId::PRIMARY,
        sort_order,
        target_camera: None,
        world_placement: Some(placement),
        reference_resolution: [1280.0, 720.0],
        screen_match_mode: acacia_ui::CanvasScreenMatchMode::MatchWidthOrHeight,
        match_width_or_height: 0.0,
        pixels_per_unit: 100.0,
        world_size,
        depth_test: false,
        face_camera: false,
    }
}

#[cfg(feature = "editor-package-acacia-ui")]
fn screen_space_canvas(document: Handle<acacia_ui::UIDocument>) -> acacia_ui::UICanvas {
    acacia_ui::UICanvas {
        document,
        mode: acacia_ui::RenderMode::ScreenSpaceOverlay,
        scale_mode: acacia_ui::CanvasScaleMode::ScaleWithScreenSize,
        target_window: acacia_window::WindowId::PRIMARY,
        sort_order: 0,
        target_camera: None,
        world_placement: None,
        reference_resolution: [960.0, 540.0],
        screen_match_mode: acacia_ui::CanvasScreenMatchMode::MatchWidthOrHeight,
        match_width_or_height: 0.5,
        pixels_per_unit: 100.0,
        world_size: [1.0, 1.0],
        depth_test: false,
        face_camera: false,
    }
}

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn runtime_ui_snapshots_replace_renderer_canvas_dom() {
    let mut renderer = ViewportRenderer::new(160, 90);
    let node_id = Uuid::new_v4();
    let entity = renderer.app.world.spawn();
    let authored_doc =
        acacia_ui::parse_ui_document(r#"<html><body><div id="play">old</div></body></html>"#);
    let handle = Handle::<acacia_ui::UIDocument>::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(authored_doc);
    renderer
        .app
        .world
        .add_component(entity, screen_space_canvas(handle));
    renderer.entity_to_node.insert(entity, node_id.to_string());

    acacia_ui::systems::ui_canvas_sync_system(&mut renderer.app.world);

    let mut document =
        acacia_ui::parse_ui_document(r#"<html><body><div id="play">new</div></body></html>"#);
    let play = document
        .dom
        .nodes
        .iter_mut()
        .find(|node| node.id.as_deref() == Some("play"))
        .expect("play node");
    play.attributes
        .push(("style:display".to_string(), "none".to_string()));

    renderer
        .apply_runtime_ui_snapshots(&[RuntimeUiCanvasSnapshot { node_id, document }])
        .expect("runtime UI snapshot applies");

    let store = renderer
        .app
        .world
        .get_resource::<acacia_ui::UiDocumentStore>()
        .expect("UI document store");
    let state = store.get(entity).expect("mounted canvas");
    let play = state
        .dom
        .nodes
        .iter()
        .find(|node| node.id.as_deref() == Some("play"))
        .expect("play node");
    assert_eq!(play.text_content.as_deref(), Some("new"));
    assert!(play
        .attributes
        .iter()
        .any(|(name, value)| name == "style:display" && value == "none"));
}

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn runtime_snapshot_applies_transform_and_runtime_ui_document_together() {
    let mut renderer = ViewportRenderer::new(160, 90);
    let node_id = Uuid::new_v4();
    let entity = renderer.app.world.spawn();
    renderer.app.world.assign_specific_id(entity, node_id);
    renderer.world_entities.push(entity);
    renderer.entity_to_node.insert(entity, node_id.to_string());
    renderer
        .app
        .world
        .add_component(entity, LocalTransform2D::identity());

    let authored_doc = acacia_ui::parse_ui_document(
        r#"<html><body><div id="state">static edit document</div></body></html>"#,
    );
    let handle = Handle::<acacia_ui::UIDocument>::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(authored_doc);
    renderer
        .app
        .world
        .add_component(entity, screen_space_canvas(handle));
    acacia_ui::systems::ui_canvas_sync_system(&mut renderer.app.world);

    let live = test_world(vec![node_2d(node_id, [12.0, 34.0])]);
    let runtime_doc = acacia_ui::parse_ui_document(
        r#"<html><body><div id="state">runtime composed document</div></body></html>"#,
    );

    renderer
        .apply_runtime_snapshot(
            &live,
            &[RuntimeUiCanvasSnapshot {
                node_id,
                document: runtime_doc,
            }],
        )
        .expect("runtime snapshot applies");

    let transform = renderer
        .app
        .world
        .get_component::<LocalTransform2D>(entity)
        .expect("runtime transform");
    assert_eq!(transform.position, Vec2::new(12.0, 34.0));

    let store = renderer
        .app
        .world
        .get_resource::<acacia_ui::UiDocumentStore>()
        .expect("UI document store");
    let state = store.get(entity).expect("mounted canvas");
    let node = state
        .dom
        .nodes
        .iter()
        .find(|node| node.id.as_deref() == Some("state"))
        .expect("state node");
    assert_eq!(
        node.text_content.as_deref(),
        Some("runtime composed document")
    );
}

// --- Pure-math `world_to_cell` round-trip + diamond hit-test --------------
// These exercise the shared mapping helper directly (no renderer/camera),
// covering both projections, negative origins, and fractional cell sizes.

/// Forward iso placement (`origin + ((gx − gy)·tw/2, −(gx + gy)·th/2)`),
/// matching the tilemap shader. Delegates to the shared production placement
/// helper so the test exercises the same math the renderer uses, then
/// round-trips cell → centre → cell.
fn iso_center(origin: Vec2, tw: f32, th: f32, gx: i32, gy: i32) -> Vec2 {
    origin
        + acacia_tilemap::Projection::Isometric
            .cell_centre_local(glam::IVec2::new(gx, gy), Vec2::new(tw, th))
}

#[test]
fn world_to_cell_orthogonal_round_trips_every_cell_center() {
    // ppu 50, 16px tiles -> tw = th = 0.32. Origin offset and a 5x3 grid.
    let origin = Vec2::new(-1.5, 2.25);
    let size = glam::UVec2::new(5, 3);
    let tile_px = glam::UVec2::splat(16);
    let ppu = 50.0;
    let tw = 16.0 / ppu; // 0.32
    for gy in 0..size.y {
        for gx in 0..size.x {
            // Ortho cell (gx, gy) min corner + half-cell = its centre.
            let centre = origin + Vec2::new((gx as f32 + 0.5) * tw, (gy as f32 + 0.5) * tw);
            assert_eq!(
                world_to_cell(
                    centre,
                    origin,
                    size,
                    tile_px,
                    ppu,
                    acacia_tilemap::Projection::Orthogonal,
                ),
                Some(glam::UVec2::new(gx, gy)),
                "ortho centre of ({gx},{gy}) must map back to ({gx},{gy})"
            );
        }
    }
}

#[test]
fn world_to_cell_orthogonal_rejects_below_left_and_out_of_bounds() {
    let origin = Vec2::ZERO;
    let size = glam::UVec2::splat(4);
    let tile_px = glam::UVec2::splat(16);
    let ppu = 100.0;
    let p = acacia_tilemap::Projection::Orthogonal;
    // Below/left of origin: must be None, never a wrapped u32 cell.
    assert_eq!(
        world_to_cell(Vec2::new(-0.01, 0.05), origin, size, tile_px, ppu, p),
        None
    );
    assert_eq!(
        world_to_cell(Vec2::new(0.05, -0.01), origin, size, tile_px, ppu, p),
        None
    );
    // Past the far edge (grid spans [0, 0.64)).
    assert_eq!(
        world_to_cell(Vec2::splat(0.70), origin, size, tile_px, ppu, p),
        None
    );
    // In-bounds sanity.
    assert_eq!(
        world_to_cell(Vec2::splat(0.08), origin, size, tile_px, ppu, p),
        Some(glam::UVec2::new(0, 0))
    );
}

#[test]
fn world_to_cell_isometric_round_trips_every_cell_center() {
    // Fractional, non-square tiles: tw = 0.5, th = 0.25 (32x16 px @ ppu 64).
    // Negative origin to exercise sign handling.
    let origin = Vec2::new(-0.75, 0.5);
    let size = glam::UVec2::new(6, 4);
    let tile_px = glam::UVec2::new(32, 16);
    let ppu = 64.0;
    let tw = 32.0 / ppu; // 0.5
    let th = 16.0 / ppu; // 0.25
    let proj = acacia_tilemap::Projection::Isometric;
    for gy in 0..size.y {
        for gx in 0..size.x {
            let centre = iso_center(origin, tw, th, gx as i32, gy as i32);
            assert_eq!(
                world_to_cell(centre, origin, size, tile_px, ppu, proj),
                Some(glam::UVec2::new(gx, gy)),
                "iso centre of ({gx},{gy}) must round-trip to ({gx},{gy})"
            );
        }
    }
}

#[test]
fn world_to_cell_isometric_resolves_just_inside_each_diamond_edge() {
    // tw = 1.0, th = 0.5 (16x8 px @ ppu 16). A diamond's four EDGES each
    // border exactly one neighbour cell; their midpoints (relative to the
    // cell centre) and the neighbour each crosses into are (with iso rows
    // growing toward the viewer, i.e. centre Y = −(gx+gy)·th/2):
    //   upper-right edge mid (+tw/4, +th/4) -> (gx,   gy-1)
    //   upper-left  edge mid (-tw/4, +th/4) -> (gx-1, gy)
    //   lower-right edge mid (+tw/4, -th/4) -> (gx+1, gy)
    //   lower-left  edge mid (-tw/4, -th/4) -> (gx,   gy+1)
    // A point 99% of the way to the edge midpoint stays on the cell; 101%
    // crosses into that single neighbour.
    let origin = Vec2::new(0.3, -0.2);
    let size = glam::UVec2::splat(5);
    let tile_px = glam::UVec2::new(16, 8);
    let ppu = 16.0;
    let tw = 1.0;
    let th = 0.5;
    let proj = acacia_tilemap::Projection::Isometric;
    let (gx, gy) = (2, 2);
    let centre = iso_center(origin, tw, th, gx, gy);
    let cases = [
        (Vec2::new(tw * 0.25, th * 0.25), glam::UVec2::new(2, 1)),
        (Vec2::new(-tw * 0.25, th * 0.25), glam::UVec2::new(1, 2)),
        (Vec2::new(tw * 0.25, -th * 0.25), glam::UVec2::new(3, 2)),
        (Vec2::new(-tw * 0.25, -th * 0.25), glam::UVec2::new(2, 3)),
    ];
    for (edge_mid, neighbour) in cases {
        let just_inside = centre + edge_mid * 0.99;
        assert_eq!(
            world_to_cell(just_inside, origin, size, tile_px, ppu, proj),
            Some(glam::UVec2::new(gx as u32, gy as u32)),
            "99% toward edge mid {edge_mid:?} stays on ({gx},{gy})"
        );
        let just_outside = centre + edge_mid * 1.01;
        assert_eq!(
            world_to_cell(just_outside, origin, size, tile_px, ppu, proj),
            Some(neighbour),
            "101% toward edge mid {edge_mid:?} crosses into {neighbour:?}"
        );
    }
}

#[test]
fn world_to_cell_isometric_bbox_neighbor_regression_each_diagonal() {
    // The exact failure the rectangular/AABB code got wrong: a point that
    // lies inside cell C's diamond but inside a DIFFERENT cell's
    // axis-aligned bounding box. For each of the four diagonal bbox
    // neighbours of an interior cell, pick a point that is closer to C's
    // centre than to the neighbour's (so the correct iso answer is C) yet
    // sits in the overlap region the AABB test would have mis-assigned.
    //
    // tw = th = 1.0 so the diamond is a unit square rotated 45°. The
    // bbox of cell C (the rendered quad) is [-0.5, 0.5]^2 about C's centre.
    // A point like (0.3, 0.3) is inside C's bbox but its iso coords are
    // gx_c = 0.3-0.3 = 0, gy_c = -0.3-0.3 = -0.6 -> rounds to (gx, gy-1):
    // the bbox neighbour. The point closer in (0.2, 0.2) -> gy_c = -0.4 ->
    // rounds to C. We assert the boundary resolves to the lattice answer,
    // not the bbox answer.
    let origin = Vec2::new(-2.0, 1.0);
    let size = glam::UVec2::splat(6);
    let tile_px = glam::UVec2::splat(10);
    let ppu = 10.0; // tw = th = 1.0
    let tw = 1.0;
    let th = 1.0;
    let proj = acacia_tilemap::Projection::Isometric;
    let (gx, gy) = (3, 3);
    let centre = iso_center(origin, tw, th, gx, gy);

    // Four diagonal offsets within C's [-0.5,0.5]^2 bbox. Each is closer to
    // C than to the diamond-adjacent cell, so the lattice answer is C —
    // even though the offset shares C's bounding box with a neighbour the
    // AABB code could have returned.
    let diagonals = [
        Vec2::new(0.2, 0.2),   // toward bbox neighbour (gx, gy-1)
        Vec2::new(-0.2, 0.2),  // toward (gx-1, gy)
        Vec2::new(0.2, -0.2),  // toward (gx+1, gy)
        Vec2::new(-0.2, -0.2), // toward (gx, gy+1)
    ];
    for d in diagonals {
        assert_eq!(
            world_to_cell(centre + d, origin, size, tile_px, ppu, proj),
            Some(glam::UVec2::new(gx as u32, gy as u32)),
            "diagonal offset {d:?} inside C's bbox must still resolve to C ({gx},{gy})"
        );
    }

    // And the matching far-diagonal points (just past the diamond edge)
    // resolve to the diamond neighbour, confirming the boundary is the
    // diamond, not the bbox.
    let edge_cases = [
        (
            Vec2::new(0.35, 0.35),
            glam::UVec2::new(gx as u32, gy as u32 - 1),
        ),
        (
            Vec2::new(-0.35, 0.35),
            glam::UVec2::new(gx as u32 - 1, gy as u32),
        ),
        (
            Vec2::new(0.35, -0.35),
            glam::UVec2::new(gx as u32 + 1, gy as u32),
        ),
        (
            Vec2::new(-0.35, -0.35),
            glam::UVec2::new(gx as u32, gy as u32 + 1),
        ),
    ];
    for (d, expected) in edge_cases {
        assert_eq!(
            world_to_cell(centre + d, origin, size, tile_px, ppu, proj),
            Some(expected),
            "offset {d:?} past C's diamond edge resolves to diamond neighbour {expected:?}"
        );
    }
}

#[test]
fn world_to_cell_isometric_out_of_bounds_returns_none() {
    let origin = Vec2::ZERO;
    let size = glam::UVec2::splat(3);
    let tile_px = glam::UVec2::splat(16);
    let ppu = 16.0; // tw = th = 1.0
    let proj = acacia_tilemap::Projection::Isometric;
    // Cell (0,0) centre is at origin. A point far to the left maps to a
    // negative gx and/or gy -> None, never a wrapped cell.
    assert_eq!(
        world_to_cell(Vec2::new(-5.0, 0.0), origin, size, tile_px, ppu, proj),
        None
    );
    // Far up-world (+Y, away from the viewer) -> both gx, gy negative -> None.
    assert_eq!(
        world_to_cell(Vec2::new(0.0, 10.0), origin, size, tile_px, ppu, proj),
        None
    );
    // The origin cell still resolves.
    assert_eq!(
        world_to_cell(origin, origin, size, tile_px, ppu, proj),
        Some(glam::UVec2::new(0, 0))
    );
}

#[test]
fn world_to_cell_degenerate_inputs_return_none() {
    let origin = Vec2::ZERO;
    let tile_px = glam::UVec2::splat(16);
    for proj in [
        acacia_tilemap::Projection::Orthogonal,
        acacia_tilemap::Projection::Isometric,
    ] {
        // Zero-size grid.
        assert_eq!(
            world_to_cell(Vec2::ZERO, origin, glam::UVec2::ZERO, tile_px, 100.0, proj),
            None
        );
        // Zero tile size.
        assert_eq!(
            world_to_cell(
                Vec2::ZERO,
                origin,
                glam::UVec2::splat(4),
                glam::UVec2::ZERO,
                100.0,
                proj,
            ),
            None
        );
    }
}

#[test]
fn pick_2d_sprite_center_returns_node() {
    // 64px sprite, ppu 100 -> 0.64 world units, camera at origin. The center
    // pixel maps to world origin, which sits inside the centered sprite.
    let mut r = ViewportRenderer::new(256, 256);
    let renderer =
        acacia_render2d::SpriteRenderer2D::new(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)));
    spawn_sprite_node(&mut r, "sprite", Vec2::ZERO, renderer);
    r.configure_editor_camera_2d();

    assert_eq!(r.pick_node_at(128.0, 128.0).as_deref(), Some("sprite"));
}

#[test]
fn pick_2d_sprite_misses_outside_bounds() {
    let mut r = ViewportRenderer::new(256, 256);
    let renderer =
        acacia_render2d::SpriteRenderer2D::new(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)));
    spawn_sprite_node(&mut r, "sprite", Vec2::ZERO, renderer);
    r.configure_editor_camera_2d();

    // Top-left corner pixel is far outside the small centered sprite.
    assert_eq!(r.pick_node_at(2.0, 2.0), None);
}

#[test]
fn pick_2d_rotated_sprite_hits_inside_obb_and_misses_axis_aligned_corner() {
    // A tall sprite (16x128 px) rotated 90 deg becomes wide. A point that
    // would be inside the unrotated box (above center, along local +Y) ends
    // up outside the rotated OBB, and a point along the new wide axis lands
    // inside it.
    let mut r = ViewportRenderer::new(256, 256);
    let sprite = {
        // 16 wide x 128 tall, ppu 100 -> 0.16 x 1.28 world units.
        let h = Handle::<acacia_render2d::Sprite>::new(AssetId::new());
        let s = acacia_render2d::Sprite::from_atlas(
            loaded_atlas_2d(),
            acacia_render2d::Rect2::new(Vec2::ZERO, Vec2::new(16.0, 128.0)),
            Vec2::splat(0.5),
            100.0,
        );
        h.set_loading();
        h.set_loaded(s);
        h
    };
    let entity = r.app.world.spawn();
    r.app.world.add_component(
        entity,
        GlobalTransform2D {
            position: Vec2::ZERO,
            rotation: std::f32::consts::FRAC_PI_2,
            scale: Vec2::ONE,
        },
    );
    r.app
        .world
        .add_component(entity, acacia_render2d::SpriteRenderer2D::new(sprite));
    r.entity_to_node.insert(entity, "tall".to_string());
    r.configure_editor_camera_2d();

    // World point 0.5 units along +X: inside the rotated (now-wide) box, but
    // outside the unrotated 0.16-wide box.
    let on_x = world_to_pixel(&r, Vec2::new(0.5, 0.0));
    assert_eq!(
        r.pick_node_at(on_x.x, on_x.y).as_deref(),
        Some("tall"),
        "point along the rotated long axis must hit"
    );
    // World point 0.5 units along +Y: inside the unrotated tall box, but the
    // 90-deg rotation makes the box only 0.16 tall there -> miss.
    let on_y = world_to_pixel(&r, Vec2::new(0.0, 0.5));
    assert_eq!(
        r.pick_node_at(on_y.x, on_y.y),
        None,
        "point along the original long axis must miss after rotation"
    );
}

#[test]
fn pick_2d_overlapping_sprites_topmost_layer_wins() {
    let mut r = ViewportRenderer::new(256, 256);
    let lower =
        acacia_render2d::SpriteRenderer2D::new(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)))
            .with_sort_layer(0)
            .with_order(50);
    let upper =
        acacia_render2d::SpriteRenderer2D::new(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)))
            .with_sort_layer(1)
            .with_order(0);
    spawn_sprite_node(&mut r, "lower", Vec2::ZERO, lower);
    spawn_sprite_node(&mut r, "upper", Vec2::ZERO, upper);
    r.configure_editor_camera_2d();

    // Higher sort_layer wins even though the lower has a higher order.
    assert_eq!(r.pick_node_at(128.0, 128.0).as_deref(), Some("upper"));
}

#[test]
fn pick_2d_overlapping_sprites_topmost_order_wins_within_layer() {
    let mut r = ViewportRenderer::new(256, 256);
    let back =
        acacia_render2d::SpriteRenderer2D::new(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)))
            .with_sort_layer(3)
            .with_order(1);
    let front =
        acacia_render2d::SpriteRenderer2D::new(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)))
            .with_sort_layer(3)
            .with_order(2);
    spawn_sprite_node(&mut r, "back", Vec2::ZERO, back);
    spawn_sprite_node(&mut r, "front", Vec2::ZERO, front);
    r.configure_editor_camera_2d();

    assert_eq!(r.pick_node_at(128.0, 128.0).as_deref(), Some("front"));
}

#[test]
fn pick_2d_skips_invisible_sprite() {
    let mut r = ViewportRenderer::new(256, 256);
    let hidden =
        acacia_render2d::SpriteRenderer2D::new(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)))
            .with_visible(false);
    spawn_sprite_node(&mut r, "hidden", Vec2::ZERO, hidden);
    r.configure_editor_camera_2d();

    assert_eq!(r.pick_node_at(128.0, 128.0), None);
}

#[test]
fn pick_2d_skips_unloaded_sprite() {
    let mut r = ViewportRenderer::new(256, 256);
    // Has a SpriteRenderer2D (so 2D mode triggers) but the sprite asset
    // never loads -> nothing visible, nothing to pick.
    let renderer = acacia_render2d::SpriteRenderer2D::new(unloaded_sprite_2d());
    spawn_sprite_node(&mut r, "ghost", Vec2::ZERO, renderer);
    assert!(
        r.has_2d_editor_surface(),
        "an unloaded sprite still flips 2D mode on"
    );
    r.configure_editor_camera_2d();

    assert_eq!(r.pick_node_at(128.0, 128.0), None);
}

#[test]
fn pick_2d_pivot_override_shifts_hit_region() {
    // A sprite pivoted at its bottom-left corner extends up-and-right from
    // its position, so the point one quarter-width up-and-right is inside,
    // while the same point relative to a centered pivot would be near the
    // edge. We assert the corner-pivot sprite is hit at a world point that
    // the asset (centered) pivot would miss.
    let mut r = ViewportRenderer::new(256, 256);

    // ppu 100, 64px -> 0.64 world units. Asset pivot is centered (0.5,0.5).
    let centered =
        acacia_render2d::SpriteRenderer2D::new(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)));
    let centered_entity = spawn_sprite_node(&mut r, "centered", Vec2::ZERO, centered);
    r.configure_editor_camera_2d();

    // World point at (0.6, 0.6): outside the centered sprite (half-extent
    // 0.32) -> miss.
    let p = world_to_pixel(&r, Vec2::new(0.6, 0.6));
    assert_eq!(
        r.pick_node_at(p.x, p.y),
        None,
        "(0.6, 0.6) lies outside the centered sprite"
    );

    // Override the pivot to the bottom-left corner (0,0). Now the sprite's
    // body spans [0, 0.64] in both axes from its position, so (0.6, 0.6) is
    // inside it.
    if let Some(rend) = r
        .app
        .world
        .get_component_mut::<acacia_render2d::SpriteRenderer2D>(centered_entity)
    {
        *rend = rend
            .clone()
            .with_pivot(acacia_render2d::PivotMode::Override(Vec2::ZERO));
    }
    assert_eq!(
        r.pick_node_at(p.x, p.y).as_deref(),
        Some("centered"),
        "corner pivot extends the body up-and-right to cover (0.6, 0.6)"
    );
}

/// Spawn a position-only tilemap node and return its entity. The tilemap
/// starts all-empty (`Tilemap::empty`); seed occupied cells with
/// [`Tilemap::set_tile`] via `world.get_component_mut` as the test needs.
fn spawn_tilemap_node(
    r: &mut ViewportRenderer,
    id: &str,
    origin: Vec2,
    size: glam::UVec2,
    tile_px: u32,
    sort_layer: u8,
    sort_order: i16,
    projection: acacia_tilemap::Projection,
) -> Entity {
    let entity = r.app.world.spawn();
    r.app.world.add_component(
        entity,
        GlobalTransform2D {
            position: origin,
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );
    let tilemap = acacia_tilemap::Tilemap::empty(
        loaded_tileset_2d(glam::UVec2::splat(tile_px)),
        Handle::<acacia_tilemap::TileData>::new(AssetId::new()),
        size,
        sort_layer,
        sort_order,
    )
    .with_projection(projection);
    r.app.world.add_component(entity, tilemap);
    r.entity_to_node.insert(entity, id.to_string());
    entity
}

/// Mark tile `(x, y)` occupied (tile id `0`) on the tilemap component of
/// `entity`.
fn occupy_tile(r: &mut ViewportRenderer, entity: Entity, x: u32, y: u32) {
    let tilemap = r
        .app
        .world
        .get_component_mut::<acacia_tilemap::Tilemap>(entity)
        .expect("entity has a Tilemap component");
    tilemap
        .set_tile(x, y, Some(0))
        .expect("tile coordinate in bounds");
}

#[test]
fn pick_2d_tilemap_occupied_cell_returns_node() {
    // 4x4 grid of 16px tiles, ppu 100 -> 0.16 world units per tile -> the
    // map spans [0, 0.64] in both axes from its origin at (-0.32, -0.32),
    // i.e. centered on the origin. The centre pixel maps to world (0, 0),
    // which is cell (2, 2) in local space [0.32, 0.32].
    let mut r = ViewportRenderer::new(256, 256);
    let entity = spawn_tilemap_node(
        &mut r,
        "map",
        Vec2::splat(-0.32),
        glam::UVec2::splat(4),
        16,
        0,
        0,
        acacia_tilemap::Projection::Orthogonal,
    );
    occupy_tile(&mut r, entity, 2, 2);
    r.configure_editor_camera_2d();

    // Centre pixel -> world origin -> occupied cell (2, 2) -> hit.
    assert_eq!(r.pick_node_at(128.0, 128.0).as_deref(), Some("map"));
    // A pixel mapping far outside the small map -> miss.
    let outside = world_to_pixel(&r, Vec2::new(2.0, 2.0));
    assert_eq!(r.pick_node_at(outside.x, outside.y), None);
}

#[test]
fn pick_2d_tilemap_empty_cell_inside_aabb_misses() {
    // Occupied cell (0, 0) only. The centre pixel maps to cell (2, 2),
    // which is empty though well inside the layer AABB -> miss.
    let mut r = ViewportRenderer::new(256, 256);
    let entity = spawn_tilemap_node(
        &mut r,
        "map",
        Vec2::splat(-0.32),
        glam::UVec2::splat(4),
        16,
        0,
        0,
        acacia_tilemap::Projection::Orthogonal,
    );
    occupy_tile(&mut r, entity, 0, 0);
    r.configure_editor_camera_2d();

    // Centre pixel (cell 2,2) is empty -> miss, even though it is inside
    // the AABB that the old whole-layer test would have hit.
    assert_eq!(r.pick_node_at(128.0, 128.0), None);
    // The occupied corner cell (0, 0) spans world [-0.32, -0.16] -> centre
    // (-0.24, -0.24) -> hit.
    let on_cell = world_to_pixel(&r, Vec2::splat(-0.24));
    assert_eq!(r.pick_node_at(on_cell.x, on_cell.y).as_deref(), Some("map"));
}

#[test]
fn pick_2d_tilemap_far_edge_cells_hit() {
    // Occupy the last row/column cell (3, 3): its world AABB is
    // [0.16, 0.32] in both axes. Its centre (0.24, 0.24) must hit, while
    // a point just past the map's far edge (0.33, 0.33) must miss.
    let mut r = ViewportRenderer::new(256, 256);
    let entity = spawn_tilemap_node(
        &mut r,
        "map",
        Vec2::splat(-0.32),
        glam::UVec2::splat(4),
        16,
        0,
        0,
        acacia_tilemap::Projection::Orthogonal,
    );
    occupy_tile(&mut r, entity, 3, 3);
    r.configure_editor_camera_2d();

    let on_cell = world_to_pixel(&r, Vec2::splat(0.24));
    assert_eq!(
        r.pick_node_at(on_cell.x, on_cell.y).as_deref(),
        Some("map"),
        "far-corner cell (3,3) is occupied -> hit"
    );
    // Just past the far edge of the map (extent ends at +0.32 world).
    let past_edge = world_to_pixel(&r, Vec2::splat(0.4));
    assert_eq!(r.pick_node_at(past_edge.x, past_edge.y), None);
}

#[test]
fn pick_2d_tilemap_below_left_of_origin_misses() {
    // Exercise the negative-local guard: a point left/below the origin
    // must never wrap into a valid cell. Occupy everything so only the
    // guard (not emptiness) can produce the miss.
    let mut r = ViewportRenderer::new(256, 256);
    let entity = spawn_tilemap_node(
        &mut r,
        "map",
        Vec2::ZERO,
        glam::UVec2::splat(4),
        16,
        0,
        0,
        acacia_tilemap::Projection::Orthogonal,
    );
    for y in 0..4 {
        for x in 0..4 {
            occupy_tile(&mut r, entity, x, y);
        }
    }
    r.configure_editor_camera_2d();

    // Origin is (0, 0); cell (0, 0) spans world [0, 0.16]. A point at
    // (-0.05, -0.05) is below-left of the origin -> miss (guard), not a
    // wrapped-u32 cell.
    let below_left = world_to_pixel(&r, Vec2::splat(-0.05));
    assert_eq!(r.pick_node_at(below_left.x, below_left.y), None);
    // Sanity: the in-bounds occupied origin cell still hits.
    let inside = world_to_pixel(&r, Vec2::splat(0.08));
    assert_eq!(r.pick_node_at(inside.x, inside.y).as_deref(), Some("map"));
}

#[test]
fn pick_2d_tilemap_unhydrated_all_none_never_hits() {
    // An unhydrated map (all-None tiles, as `Tilemap::empty` produces)
    // must not steal picks anywhere inside its AABB.
    let mut r = ViewportRenderer::new(256, 256);
    spawn_tilemap_node(
        &mut r,
        "map",
        Vec2::splat(-0.32),
        glam::UVec2::splat(4),
        16,
        0,
        0,
        acacia_tilemap::Projection::Orthogonal,
    );
    r.configure_editor_camera_2d();

    // Centre of the AABB -> miss because every cell is empty.
    assert_eq!(r.pick_node_at(128.0, 128.0), None);
}

#[test]
fn pick_2d_higher_layer_empty_cell_falls_through_to_lower() {
    // The dogfood scenario: a top-layer tilemap whose clicked cell is empty
    // must fall through to a lower tilemap whose cell at that spot is
    // occupied. Both maps are centred on the origin; the centre pixel lands
    // on cell (2, 2) of each.
    let mut r = ViewportRenderer::new(256, 256);

    // Lower map on layer 0 with cell (2, 2) occupied.
    let lower = spawn_tilemap_node(
        &mut r,
        "lower",
        Vec2::splat(-0.32),
        glam::UVec2::splat(4),
        16,
        0,
        0,
        acacia_tilemap::Projection::Orthogonal,
    );
    occupy_tile(&mut r, lower, 2, 2);

    // Upper map on layer 5 with cell (2, 2) EMPTY (cell (0, 0) occupied
    // elsewhere so the map is hydrated, just transparent at the click).
    let upper = spawn_tilemap_node(
        &mut r,
        "upper",
        Vec2::splat(-0.32),
        glam::UVec2::splat(4),
        16,
        5,
        0,
        acacia_tilemap::Projection::Orthogonal,
    );
    occupy_tile(&mut r, upper, 0, 0);
    r.configure_editor_camera_2d();

    // The empty top cell falls through to the lower map's occupied cell.
    assert_eq!(
        r.pick_node_at(128.0, 128.0).as_deref(),
        Some("lower"),
        "top layer's empty cell must not steal the pick from the lower map"
    );

    // Where the upper map IS occupied (cell 0,0, world centre -0.24,-0.24)
    // it wins on its higher layer.
    let on_upper = world_to_pixel(&r, Vec2::splat(-0.24));
    assert_eq!(
        r.pick_node_at(on_upper.x, on_upper.y).as_deref(),
        Some("upper"),
        "upper map's occupied cell wins on the higher sort layer"
    );
}

/// World-space centre of isometric cell `(gx, gy)` for a map whose
/// `(0, 0)` tile centre sits at `origin`, using the live test ppu and the
/// given pixel tile size. Mirrors the shader's iso placement
/// `origin + ((gx − gy)·tw/2, −(gx + gy)·th/2)` so the editor iso tests can
/// aim clicks at exact cell centres / edges.
fn iso_cell_center(r: &ViewportRenderer, origin: Vec2, tile_px: u32, gx: i32, gy: i32) -> Vec2 {
    let ppu = r
        .app
        .world
        .get_resource::<acacia_render2d::PixelsPerUnit>()
        .copied()
        .unwrap_or_default()
        .0;
    let t = tile_px as f32 / ppu;
    origin
        + acacia_tilemap::Projection::Isometric
            .cell_centre_local(glam::IVec2::new(gx, gy), Vec2::splat(t))
}

#[test]
fn pick_2d_isometric_cell_centers_resolve_to_their_cell() {
    // Cell-precise iso picking: a click on a cell's diamond centre selects
    // that cell only when it is occupied; an empty cell centre misses even
    // though it sits well inside the layer's axis-aligned AABB (the old
    // fallback would have hit it).
    let origin = Vec2::splat(-0.32);
    let mut r = ViewportRenderer::new(256, 256);
    let iso = spawn_tilemap_node(
        &mut r,
        "iso",
        origin,
        glam::UVec2::splat(4),
        16,
        0,
        0,
        acacia_tilemap::Projection::Isometric,
    );
    // Occupy a handful of cells spread across the diamond.
    occupy_tile(&mut r, iso, 1, 1);
    occupy_tile(&mut r, iso, 3, 0);
    occupy_tile(&mut r, iso, 0, 3);
    r.configure_editor_camera_2d();

    for (gx, gy) in [(1, 1), (3, 0), (0, 3)] {
        let p = world_to_pixel(&r, iso_cell_center(&r, origin, 16, gx, gy));
        assert_eq!(
            r.pick_node_at(p.x, p.y).as_deref(),
            Some("iso"),
            "occupied iso cell ({gx},{gy}) centre must hit"
        );
    }
    // An EMPTY cell centre misses despite being inside the AABB.
    let empty = world_to_pixel(&r, iso_cell_center(&r, origin, 16, 2, 2));
    assert_eq!(
        r.pick_node_at(empty.x, empty.y),
        None,
        "empty iso cell centre must not pick (cell-precise, not AABB)"
    );
    // Far outside the layer -> miss.
    let outside = world_to_pixel(&r, Vec2::new(2.0, 2.0));
    assert_eq!(r.pick_node_at(outside.x, outside.y), None);
}

#[test]
fn pick_2d_isometric_diamond_neighbor_does_not_steal_click() {
    // Regression: the AABB fallback let a click inside an occupied cell's
    // diamond — but inside a *bounding-box neighbour's* AABB — resolve to
    // the wrong layer/cell. Here only cell (2, 1) is occupied. A point just
    // inside (2, 1)'s diamond, sitting in the +x quadrant toward bbox
    // neighbour (2, 0)/(3, 1), must still resolve to (2, 1) and hit; the
    // matching point past the diamond edge (which lands on an empty
    // neighbour) must miss.
    let origin = Vec2::splat(-0.32);
    let mut r = ViewportRenderer::new(256, 256);
    let iso = spawn_tilemap_node(
        &mut r,
        "iso",
        origin,
        glam::UVec2::splat(4),
        16,
        0,
        0,
        acacia_tilemap::Projection::Isometric,
    );
    occupy_tile(&mut r, iso, 2, 1);
    r.configure_editor_camera_2d();

    let centre = iso_cell_center(&r, origin, 16, 2, 1);
    let ppu = r.pixels_per_unit();
    let t = 16.0 / ppu;
    // Just inside the diamond toward +x (90% of the way to the right
    // vertex at (+tw/2, 0)) -> still cell (2, 1) -> hit.
    let inside = world_to_pixel(&r, centre + Vec2::new(0.45 * t, 0.0));
    assert_eq!(
        r.pick_node_at(inside.x, inside.y).as_deref(),
        Some("iso"),
        "point inside (2,1)'s diamond stays on (2,1)"
    );
    // Past the right vertex (110% of the way) -> diamond of empty neighbour
    // -> miss, where the old AABB fallback would have hit the layer.
    let past = world_to_pixel(&r, centre + Vec2::new(0.55 * t, 0.0));
    assert_eq!(
        r.pick_node_at(past.x, past.y),
        None,
        "point past (2,1)'s diamond edge lands on an empty neighbour -> miss"
    );
}

#[test]
fn pick_2d_isometric_empty_diamond_falls_through_to_lower_layer() {
    // The dogfood scenario in iso form: an upper iso layer whose clicked
    // diamond is empty must fall through to a lower iso layer occupied at
    // that same cell, instead of the upper layer's AABB stealing the pick.
    let origin = Vec2::splat(-0.32);
    let mut r = ViewportRenderer::new(256, 256);
    let lower = spawn_tilemap_node(
        &mut r,
        "lower",
        origin,
        glam::UVec2::splat(4),
        16,
        0,
        0,
        acacia_tilemap::Projection::Isometric,
    );
    occupy_tile(&mut r, lower, 2, 2);
    let upper = spawn_tilemap_node(
        &mut r,
        "upper",
        origin,
        glam::UVec2::splat(4),
        16,
        5,
        0,
        acacia_tilemap::Projection::Isometric,
    );
    // Upper is hydrated but its (2, 2) diamond is empty.
    occupy_tile(&mut r, upper, 0, 0);
    r.configure_editor_camera_2d();

    let on_22 = world_to_pixel(&r, iso_cell_center(&r, origin, 16, 2, 2));
    assert_eq!(
        r.pick_node_at(on_22.x, on_22.y).as_deref(),
        Some("lower"),
        "upper iso layer's empty diamond must not steal the pick"
    );
}

#[test]
fn pick_2d_sprite_over_tilemap_higher_layer_wins() {
    let mut r = ViewportRenderer::new(256, 256);

    // Tilemap on layer 0, centered on origin.
    let map_entity = r.app.world.spawn();
    r.app.world.add_component(
        map_entity,
        GlobalTransform2D {
            position: Vec2::splat(-0.32),
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );
    let tilemap = acacia_tilemap::Tilemap::empty(
        loaded_tileset_2d(glam::UVec2::splat(16)),
        Handle::<acacia_tilemap::TileData>::new(AssetId::new()),
        glam::UVec2::splat(4),
        0,
        0,
    );
    r.app.world.add_component(map_entity, tilemap);
    r.entity_to_node.insert(map_entity, "map".to_string());

    // Sprite on layer 1, overlapping the tilemap at the origin.
    let sprite =
        acacia_render2d::SpriteRenderer2D::new(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)))
            .with_sort_layer(1);
    spawn_sprite_node(&mut r, "sprite", Vec2::ZERO, sprite);
    r.configure_editor_camera_2d();

    assert_eq!(
        r.pick_node_at(128.0, 128.0).as_deref(),
        Some("sprite"),
        "the higher-layer sprite wins over the tilemap underneath"
    );
}

#[cfg(all(
    feature = "editor-package-acacia-render2d",
    feature = "editor-package-acacia-ui"
))]
#[test]
fn pick_2d_world_space_canvas_returns_node_without_camera2d() {
    let mut r = ViewportRenderer::new(256, 256);
    let placement = r.app.world.spawn();
    r.app.world.add_component(
        placement,
        GlobalTransform2D {
            position: Vec2::ZERO,
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );
    let entity = r.app.world.spawn();
    r.app
        .world
        .add_component(entity, world_space_canvas(placement, [2.0, 2.0], 0));
    r.entity_to_node.insert(entity, "canvas".to_string());

    assert!(
        r.has_2d_editor_surface(),
        "a General world-space canvas with a 2D placement should use the 2D editor viewport path"
    );
    r.configure_editor_camera_2d();
    assert_eq!(r.pick_node_at(128.0, 128.0).as_deref(), Some("canvas"));
}

#[cfg(all(
    feature = "editor-package-acacia-render2d",
    feature = "editor-package-acacia-ui"
))]
#[test]
fn world_space_canvas_2d_surface_detects_local_placement_before_tick() {
    let mut r = ViewportRenderer::new(256, 256);
    let placement = r.app.world.spawn();
    r.app.world.add_component(
        placement,
        LocalTransform2D {
            position: Vec2::ZERO,
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );
    let entity = r.app.world.spawn();
    r.app
        .world
        .add_component(entity, world_space_canvas(placement, [2.0, 2.0], 0));
    r.entity_to_node.insert(entity, "canvas".to_string());

    assert!(
        r.has_2d_editor_surface(),
        "asset preview must choose the 2D path before transform propagation runs"
    );
}

#[test]
fn pick_2d_path_does_not_engage_for_3d_world() {
    // A pure-3D world must keep the ray-cast path: no 2D components means
    // has_2d_editor_surface is false and the cube still picks.
    let mut r = ViewportRenderer::new(256, 256);
    let entity = r.app.world.spawn();
    r.app.world.add_component(entity, at(Vec3::ZERO));
    let handle = Handle::<Mesh>::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(cube_mesh());
    r.app.world.add_component(
        entity,
        MeshFilter {
            mesh: handle,
            lod_meshes: Vec::new(),
        },
    );
    r.entity_to_node.insert(entity, "cube".to_string());

    assert!(
        !r.has_2d_editor_surface(),
        "3D world must not enter 2D mode"
    );
    assert_eq!(r.pick_node_at(128.0, 128.0).as_deref(), Some("cube"));
}

#[test]
fn sprite_world_hit_inverse_handles_negative_scale() {
    // A flipped (negative-x scale) sprite still hits through the same
    // inverse: the det sign cancels.
    let size = Vec2::splat(1.0);
    let pivot = Vec2::splat(0.5);
    assert!(sprite_world_hit(
        Vec2::new(0.3, 0.3),
        Vec2::ZERO,
        0.0,
        Vec2::new(-1.0, 1.0),
        size,
        pivot,
    ));
    // Degenerate (zero) scale is a clean miss, never a divide-by-zero hit.
    assert!(!sprite_world_hit(
        Vec2::ZERO,
        Vec2::ZERO,
        0.0,
        Vec2::new(0.0, 1.0),
        size,
        pivot,
    ));
}

#[cfg(all(
    feature = "editor-package-acacia-render2d",
    feature = "editor-package-acacia-ui"
))]
#[test]
fn canvas2d_world_hit_honors_rotation_and_degenerate_scale() {
    let transform = GlobalTransform2D {
        position: Vec2::new(1.0, -1.0),
        rotation: std::f32::consts::FRAC_PI_2,
        scale: Vec2::new(2.0, 1.0),
    };

    assert!(canvas2d_world_hit(
        Vec2::new(1.0, 0.5),
        &transform,
        [2.0, 2.0],
    ));
    assert!(!canvas2d_world_hit(
        Vec2::new(4.0, 0.5),
        &transform,
        [2.0, 2.0],
    ));
    assert!(!canvas2d_world_hit(
        Vec2::new(1.0, -1.0),
        &GlobalTransform2D {
            scale: Vec2::ZERO,
            ..transform
        },
        [2.0, 2.0],
    ));
}

/// Map a world point to its render-buffer pixel through the configured
/// editor 2D camera — the inverse of the path `pick_node_at_2d` takes.
fn world_to_pixel(r: &ViewportRenderer, world: Vec2) -> Vec2 {
    let camera = r
        .app
        .world
        .get_component::<acacia_render2d::Camera2D>(r.editor_camera_2d)
        .copied()
        .expect("editor 2D camera configured");
    let position = r.camera2d_position(r.editor_camera_2d);
    let screen = acacia_render2d::ScreenSize {
        width: r.width,
        height: r.height,
    };
    let ppu = r
        .app
        .world
        .get_resource::<acacia_render2d::PixelsPerUnit>()
        .copied()
        .unwrap_or_default();
    acacia_render2d::world_to_screen(&camera, position, world, &screen, &ppu)
}

#[test]
fn frame_fallback_buffer_is_owned_by_readback_module() {
    let viewport_src = include_str!("../viewport.rs");
    let readback_src = include_str!("readback.rs");

    assert!(
        !viewport_src.contains("fn opaque_black"),
        "viewport root should not own frame fallback buffer construction"
    );
    assert!(
        readback_src.contains("fn opaque_black"),
        "readback module should own frame fallback buffer construction"
    );
}

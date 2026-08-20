use super::*;

#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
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
    feature = "editor-package-acacia-rendering2d",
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
        MeshFilter3D {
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
    feature = "editor-package-acacia-rendering2d",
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
pub(super) fn world_to_pixel(r: &ViewportRenderer, world: Vec2) -> Vec2 {
    let camera = r
        .app
        .world
        .get_component::<acacia_render2d::Camera2D>(r.editor_camera_2d)
        .map(|camera| *camera)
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
        .map(|ppu| *ppu)
        .unwrap_or_default();
    acacia_render2d::world_to_screen(&camera, position, world, &screen, &ppu)
}

#[test]
fn frame_fallback_buffer_is_owned_by_readback_module() {
    let viewport_src = include_str!("../../viewport.rs");
    let readback_src = include_str!("../../viewport/readback.rs");

    assert!(
        !viewport_src.contains("fn opaque_black"),
        "viewport root should not own frame fallback buffer construction"
    );
    assert!(
        readback_src.contains("fn opaque_black"),
        "readback module should own frame fallback buffer construction"
    );
}

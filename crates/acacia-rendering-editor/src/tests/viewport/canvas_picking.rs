use super::*;

/// The world's pixels per world unit, never zero.
pub fn pixels_per_unit(r: &ViewportRenderer) -> f32 {
    r.app
        .world
        .get_resource::<acacia_render2d::PixelsPerUnit>()
        .map(|ppu| *ppu)
        .unwrap_or_default()
        .0
        .abs()
        .max(f32::EPSILON)
}

/// Where 2D camera `entity` sits: at its global position, else its local
/// one, else the origin.
pub fn camera2d_position(r: &ViewportRenderer, entity: Entity) -> Vec2 {
    r.app
        .world
        .get_component::<GlobalTransform2D>(entity)
        .map(|transform| transform.position)
        .or_else(|| {
            r.app
                .world
                .get_component::<acacia_ecs::LocalTransform2D>(entity)
                .map(|transform| transform.position)
        })
        .unwrap_or(Vec2::ZERO)
}

/// The runtime 2D camera a Game View draws through, by the runtime's rule,
/// leaving out the editor's own 2D camera.
pub fn active_runtime_camera2d(
    r: &ViewportRenderer,
) -> Option<(Entity, acacia_render2d::Camera2D, Vec2)> {
    let editor = r.editor_camera_2d();
    let mut cameras = Vec::new();
    r.app.world.for_each_instance::<acacia_render2d::Camera2D>(
        acacia_ecs::Active,
        |entity, camera| {
            if Some(entity) != editor {
                cameras.push((entity, *camera, ()));
            }
        },
    );
    let (entity, camera, ()) = acacia_render2d::select_active_camera2d(cameras)?;
    Some((entity, camera, camera2d_position(r, entity)))
}

/// Map a world point to its render-buffer pixel through the configured
/// editor 2D camera — the inverse of the path `pick_node_at_2d` takes.
pub fn world_to_pixel(r: &ViewportRenderer, world: Vec2) -> Vec2 {
    let editor = r.editor_camera_2d().expect("editor 2D camera");
    let camera = r
        .app
        .world
        .get_component::<acacia_render2d::Camera2D>(editor)
        .map(|camera| *camera)
        .expect("editor 2D camera configured");
    let position = camera2d_position(r, editor);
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

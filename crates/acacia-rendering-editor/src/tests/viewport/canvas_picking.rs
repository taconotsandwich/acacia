use super::*;

/// Map a world point to its render-buffer pixel through the configured
/// editor 2D camera — the inverse of the path `pick_node_at_2d` takes.
pub fn world_to_pixel(r: &ViewportRenderer, world: Vec2) -> Vec2 {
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

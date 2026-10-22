use super::*;

fn make_camera() -> Camera2D {
    Camera2D::default()
}

#[test]
fn vp_at_default_centers_origin() {
    // Identity camera (zoom=1, ppu=100, 800x600 screen, position (0, 0))
    // should produce a VP that maps world (0, 0) to clip (0, 0, ...).
    let cam = make_camera();
    let screen = ScreenSize {
        width: 800,
        height: 600,
    };
    let ppu = PixelsPerUnit(100.0);
    let vp = build_view_projection(&cam, Vec2::ZERO, &screen, &ppu);

    let world_origin = glam::Vec4::new(0.0, 0.0, 0.0, 1.0);
    let clip = vp * world_origin;
    assert!(clip.x.abs() < 1e-5);
    assert!(clip.y.abs() < 1e-5);
}

#[test]
fn vp_translates_with_camera_position() {
    // A camera at world (5, 0) should map world (5, 0) to clip (0, 0).
    let cam = make_camera();
    let screen = ScreenSize {
        width: 800,
        height: 600,
    };
    let ppu = PixelsPerUnit(100.0);
    let vp = build_view_projection(&cam, Vec2::new(5.0, 0.0), &screen, &ppu);

    let world_pt = glam::Vec4::new(5.0, 0.0, 0.0, 1.0);
    let clip = vp * world_pt;
    assert!(clip.x.abs() < 1e-5);
    assert!(clip.y.abs() < 1e-5);
}

#[test]
fn vp_at_default_maps_viewport_edges_to_unit_clip() {
    // With default ortho (half_h = h_pixels / (2*ppu*zoom)) at 800x600,
    // ppu=100, zoom=1: half_h = 3.0, half_w = 4.0 (aspect 4:3).
    // World (4, 0) should map to clip x = +1.
    let cam = make_camera();
    let screen = ScreenSize {
        width: 800,
        height: 600,
    };
    let ppu = PixelsPerUnit(100.0);
    let vp = build_view_projection(&cam, Vec2::ZERO, &screen, &ppu);

    let world_right_edge = glam::Vec4::new(4.0, 0.0, 0.0, 1.0);
    let clip = vp * world_right_edge;
    assert!(
        (clip.x - 1.0).abs() < 1e-4,
        "expected clip.x ≈ 1.0, got {}",
        clip.x
    );
}

#[test]
fn system_no_op_without_gpu_or_resources() {
    // Headless build: no GpuDevice, no SpriteRenderResources. The system
    // must silently no-op (no panic, no resource insertion). Same
    // contract as `prepare_sprite_render_resources_system`.
    let mut world = acacia_ecs::world::World::new();
    prepare_sprite_view_uniform_system(&mut world);
    assert!(world.get_resource::<SpriteViewBuffer>().is_none());
}

#[test]
fn vp_zoom_scales_viewport() {
    // Zoom = 2 halves the visible world area; world (2, 0) should map to
    // clip x = +1 (instead of x = +4 at zoom 1).
    let cam = Camera2D {
        zoom: 2.0,
        ..Default::default()
    };
    let screen = ScreenSize {
        width: 800,
        height: 600,
    };
    let ppu = PixelsPerUnit(100.0);
    let vp = build_view_projection(&cam, Vec2::ZERO, &screen, &ppu);

    let world_right_edge = glam::Vec4::new(2.0, 0.0, 0.0, 1.0);
    let clip = vp * world_right_edge;
    assert!(
        (clip.x - 1.0).abs() < 1e-4,
        "expected clip.x ≈ 1.0 at zoom 2, got {}",
        clip.x
    );
}

#[test]
fn view_uniform_key_tracks_matrix_and_colour_scale_changes() {
    let cam = make_camera();
    let screen = ScreenSize {
        width: 800,
        height: 600,
    };
    let ppu = PixelsPerUnit(100.0);
    let at = |position| build_view_projection(&cam, position, &screen, &ppu).to_cols_array_2d();
    let first = ViewUniform::new(at(Vec2::ZERO), 1.0);
    let same = ViewUniform::new(at(Vec2::ZERO), 1.0);
    let moved = ViewUniform::new(at(Vec2::new(1.0, 0.0)), 1.0);
    // Another 3D camera's exposure, from the same view.
    let rescaled = ViewUniform::new(at(Vec2::ZERO), 2.0);

    assert_eq!(view_uniform_key(&first), view_uniform_key(&same));
    assert_ne!(view_uniform_key(&first), view_uniform_key(&moved));
    assert_ne!(view_uniform_key(&first), view_uniform_key(&rescaled));
}

use super::*;
use acacia_core::engine::ToGlam;

fn approx_eq(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

fn vec2_approx_eq(a: Vec2, b: Vec2) -> bool {
    approx_eq(a.x, b.x) && approx_eq(a.y, b.y)
}

#[test]
fn default_camera2d_matches_spec() {
    let c = Camera2D::default();
    assert_eq!(c.zoom, 1.0);
    assert_eq!(c.clear_color, acacia_core::Color::BLACK);
    assert_eq!(c.priority, 0);
}

#[test]
fn default_constants_match_spec() {
    assert_eq!(DEFAULT_NEAR, -1000.0);
    assert_eq!(DEFAULT_FAR, 1000.0);
    assert_eq!(DEFAULT_ZOOM, 1.0);
    assert_eq!(DEFAULT_PIXELS_PER_UNIT, 100.0);
}

#[test]
fn viewport_rect_matches_spec_formula() {
    // zoom=2, ppu=100, screen=(800,600), camera at (10,20).
    // half_w = 800 / (2*100*2) = 2.0
    // half_h = 600 / (2*100*2) = 1.5
    // Wait — formula uses half_h = screen.height / (2*ppu*zoom), then
    // half_w = half_h * aspect.
    // half_h = 600 / (2*100*2) = 1.5
    // aspect = 800 / 600 = 1.333..
    // half_w = 1.5 * 1.333 = 2.0
    // rect: [10-2, 10+2] x [20-1.5, 20+1.5] = [8,12] x [18.5, 21.5]
    let cam = Camera2D {
        zoom: 2.0,
        ..Default::default()
    };
    let r = viewport_rect(
        &cam,
        Vec2::new(10.0, 20.0),
        &ScreenSize::new(800, 600),
        &Render2DSettings::from_ppu(PixelsPerUnit::new(100.0)),
    );
    assert!(vec2_approx_eq(r.min().to_glam(), Vec2::new(8.0, 18.5)));
    assert!(vec2_approx_eq(r.max().to_glam(), Vec2::new(12.0, 21.5)));
}

#[test]
fn viewport_rect_zoom_zero_is_finite() {
    // Failure mode: zoom = 0 must not panic and must produce a
    // finite rect.
    let cam = Camera2D {
        zoom: 0.0,
        ..Default::default()
    };
    let r = viewport_rect(
        &cam,
        Vec2::ZERO,
        &ScreenSize::new(800, 600),
        &Render2DSettings::from_ppu(PixelsPerUnit::new(100.0)),
    );
    assert!(r.min().x.is_finite() && r.min().y.is_finite());
    assert!(r.max().x.is_finite() && r.max().y.is_finite());
}

#[test]
fn pixels_per_unit_takes_only_a_finite_value_above_zero() {
    for refused in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert_eq!(PixelsPerUnit::try_new(refused), None, "{refused}");
    }
    assert_eq!(PixelsPerUnit::try_new(16.0).map(|ppu| ppu.value()), Some(16.0));
}

#[test]
fn screen_world_round_trip_center() {
    // The screen center maps to the camera position.
    let cam = Camera2D::default();
    let screen = ScreenSize::new(800, 600);
    let settings = Render2DSettings::from_ppu(PixelsPerUnit::new(100.0));
    let world = screen_to_world(&cam, Vec2::new(5.0, 7.0), Vec2::new(400.0, 300.0), &screen, &settings);
    assert!(vec2_approx_eq(world, Vec2::new(5.0, 7.0)));

    let screen_back = world_to_screen(&cam, Vec2::new(5.0, 7.0), Vec2::new(5.0, 7.0), &screen, &settings);
    assert!(vec2_approx_eq(screen_back, Vec2::new(400.0, 300.0)));
}

#[test]
fn screen_world_round_trip_offset_point() {
    let cam = Camera2D::default();
    let screen = ScreenSize::new(800, 600);
    let settings = Render2DSettings::from_ppu(PixelsPerUnit::new(100.0));
    let cam_pos = Vec2::new(5.0, 7.0);
    let world_pt = Vec2::new(6.0, 8.0);
    let screen_pt = world_to_screen(&cam, cam_pos, world_pt, &screen, &settings);
    let world_back = screen_to_world(&cam, cam_pos, screen_pt, &screen, &settings);
    assert!(vec2_approx_eq(world_back, world_pt));
}

#[test]
fn pixel_perfect_viewport_framing_modes_resolve_virtual_extent_and_letterbox_bars() {
    let settings = Render2DSettings::from_ppu(PixelsPerUnit::new(16.0));
    let base = Camera2D::default()
        .with_scaling_mode(PixelScalingMode::PixelPerfectViewport)
        .with_reference_resolution(Vector2Int::new(320, 180))
        .expect("valid reference resolution");

    // Letterbox on 1920x1200 (16:10): 6x integer scale -> 1920x1080 centered at (0, 60).
    let letterbox = base.with_framing_mode(PixelFramingMode::Letterbox);
    let screen_16_10 = ScreenSize::new(1920, 1200);
    let proj_lb = resolve_camera_2d_projection(&letterbox, Vec2::ZERO, &screen_16_10, &settings);
    assert_eq!(proj_lb.render_extent, Some((320, 180)));
    assert_eq!(proj_lb.active_pixels.x, 0);
    assert_eq!(proj_lb.active_pixels.y, 60);
    assert_eq!(proj_lb.active_pixels.width, 1920);
    assert_eq!(proj_lb.active_pixels.height, 1080);
    assert_eq!(proj_lb.half_extents, (10.0, 5.625));
    // Top of virtual canvas (+5.625 world Y) lands at screen Y = 60, not 0.
    let top_screen = world_to_screen(&letterbox, Vec2::ZERO, Vec2::new(0.0, 5.625), &screen_16_10, &settings);
    assert!(vec2_approx_eq(top_screen, Vec2::new(960.0, 60.0)));
    let top_world = screen_to_world(&letterbox, Vec2::ZERO, Vec2::new(960.0, 60.0), &screen_16_10, &settings);
    assert!(vec2_approx_eq(top_world, Vec2::new(0.0, 5.625)));

    // Letterbox on 1366x768: 4x integer scale -> 1280x720 centered at (43, 24).
    let proj_1366 = resolve_camera_2d_projection(&letterbox, Vec2::ZERO, &ScreenSize::new(1366, 768), &settings);
    assert_eq!(proj_1366.render_extent, Some((320, 180)));
    assert_eq!(
        (
            proj_1366.active_pixels.x,
            proj_1366.active_pixels.y,
            proj_1366.active_pixels.width,
            proj_1366.active_pixels.height
        ),
        (43, 24, 1280, 720)
    );

    // Letterbox when output is smaller than reference resolution preserves aspect without bars overflowing.
    let proj_small = resolve_camera_2d_projection(&letterbox, Vec2::ZERO, &ScreenSize::new(160, 120), &settings);
    assert_eq!(proj_small.render_extent, Some((320, 180)));
    assert_eq!(
        (
            proj_small.active_pixels.x,
            proj_small.active_pixels.y,
            proj_small.active_pixels.width,
            proj_small.active_pixels.height
        ),
        (0, 15, 160, 90)
    );

    // Expand on 1920x1200: 6x scale expands height from 180 to 200 virtual pixels with no bars.
    let expand = base.with_framing_mode(PixelFramingMode::Expand);
    let proj_exp = resolve_camera_2d_projection(&expand, Vec2::ZERO, &screen_16_10, &settings);
    assert_eq!(proj_exp.render_extent, Some((320, 200)));
    assert_eq!(proj_exp.active_pixels, proj_exp.base_pixels);
    assert_eq!(proj_exp.half_extents, (10.0, 6.25));

    // Crop on 1920x1200: crops width from 320 to 288 virtual pixels with no bars.
    let crop = base.with_framing_mode(PixelFramingMode::Crop);
    let proj_crop = resolve_camera_2d_projection(&crop, Vec2::ZERO, &screen_16_10, &settings);
    assert_eq!(proj_crop.render_extent, Some((288, 180)));
    assert_eq!(proj_crop.active_pixels, proj_crop.base_pixels);

    // Stretch on 1920x1200: keeps 320x180 virtual extent stretched across full 1920x1200 target.
    let stretch = base.with_framing_mode(PixelFramingMode::Stretch);
    let proj_stretch = resolve_camera_2d_projection(&stretch, Vec2::ZERO, &screen_16_10, &settings);
    assert_eq!(proj_stretch.render_extent, Some((320, 180)));
    assert_eq!(proj_stretch.active_pixels, proj_stretch.base_pixels);
}

#[test]
fn pixel_perfect_direct_uses_integer_pixel_zoom_without_virtual_render_target() {
    let settings = Render2DSettings::from_ppu(PixelsPerUnit::new(16.0));
    let screen = ScreenSize::new(1920, 1200);
    let direct_expand = Camera2D::default()
        .with_scaling_mode(PixelScalingMode::PixelPerfectDirect)
        .with_reference_resolution(Vector2Int::new(320, 180))
        .expect("valid reference resolution")
        .with_framing_mode(PixelFramingMode::Expand);
    let proj = resolve_camera_2d_projection(&direct_expand, Vec2::ZERO, &screen, &settings);
    assert_eq!(proj.render_extent, None);
    // k = min(1920/320, 1200/180) = 6 -> visible texels = 320 x 200 -> half_extents = (10.0, 6.25).
    assert_eq!(proj.half_extents, (10.0, 6.25));
    assert_eq!(
        direct_expand.fit_zoom(Vector2::new(10.0, 6.25), &screen, &settings),
        Some(2.0)
    );
}

#[test]
fn pixel_snap_modes_quantize_camera_origin_across_even_and_odd_resolutions() {
    let settings = Render2DSettings::from_ppu(PixelsPerUnit::new(100.0));
    let screen = ScreenSize::new(321, 180);
    let cam = Camera2D::default()
        .with_scaling_mode(PixelScalingMode::PixelPerfectViewport)
        .with_reference_resolution(Vector2Int::new(321, 180))
        .expect("valid reference resolution")
        .with_pixel_snap_mode(Some(PixelSnapMode::Vertex));

    // Odd virtual width 321 (half_w = 1.605, step = 0.01): min corner must still land on an exact
    // 0.01 multiple (-1.60) rather than drifting by half a texel.
    let rect = viewport_rect(&cam, Vec2::new(0.004, -0.003), &screen, &settings);
    let min_texel_x = (rect.min().x / 0.01).round() * 0.01;
    let min_texel_y = (rect.min().y / 0.01).round() * 0.01;
    assert!(approx_eq(rect.min().x, min_texel_x));
    assert!(approx_eq(rect.min().y, min_texel_y));

    let proj = resolve_camera_2d_projection(&cam, Vec2::new(0.004, -0.003), &screen, &settings);
    assert!(approx_eq(proj.vertex_pixel_snap[0], rect.min().x));
    assert!(approx_eq(proj.vertex_pixel_snap[1], rect.min().y));
    assert!(approx_eq(proj.vertex_pixel_snap[2], 0.01));
    assert!(approx_eq(proj.vertex_pixel_snap[3], 0.01));

    // Odd reference width (321): stepping camera position by 1 texel across min_x = 0
    // (cam_x = 159..=162 texels) must advance min_x by 1 texel every step without a 2-texel jump.
    for ppu_step in [16.0_f32, 100.0_f32] {
        let step = 1.0 / ppu_step;
        let step_settings = Render2DSettings::from_ppu(PixelsPerUnit::new(ppu_step));
        let mins: Vec<i32> = [159, 160, 161, 162]
            .into_iter()
            .map(|k| {
                let r = viewport_rect(&cam, Vec2::new(k as f32 * step, 0.0), &screen, &step_settings);
                (r.min().x / step).round() as i32
            })
            .collect();
        assert_eq!(
            mins,
            vec![-1, 0, 1, 2],
            "ppu={ppu_step}: odd-width camera min_x across zero"
        );
    }
}

#[test]
fn pixel_perfect_defaults_inherit_when_unset_and_yield_to_explicit_camera_overrides() {
    let default_cam = Camera2D::default();
    assert_eq!(default_cam.pixel_snap_mode(), None);
    assert_eq!(default_cam.upscale_filter(), None);

    let settings = Render2DSettings {
        ppu: PixelsPerUnit::new(100.0),
        pixel_snap_mode: PixelSnapMode::Vertex,
        upscale_filter: PixelUpscaleFilter::SharpBilinear,
    };
    let screen = ScreenSize::new(320, 180);
    let pos = Vec2::new(0.004, -0.003);

    // Unset camera inherits both project defaults.
    let inherited = resolve_camera_2d_projection(&default_cam, pos, &screen, &settings);
    assert_eq!(inherited.pixel_snap_mode, PixelSnapMode::Vertex);
    assert_eq!(inherited.upscale_filter, PixelUpscaleFilter::SharpBilinear);
    assert!(vec2_approx_eq(inherited.center, Vec2::ZERO));
    assert!(approx_eq(inherited.vertex_pixel_snap[2], 0.01));

    // Explicit `Some(PixelSnapMode::None)` turns snapping off while keeping project upscale filter.
    let snap_off = default_cam.with_pixel_snap_mode(Some(PixelSnapMode::None));
    let proj_off = resolve_camera_2d_projection(&snap_off, pos, &screen, &settings);
    assert_eq!(proj_off.pixel_snap_mode, PixelSnapMode::None);
    assert_eq!(proj_off.upscale_filter, PixelUpscaleFilter::SharpBilinear);
    assert!(vec2_approx_eq(proj_off.center, pos));
    assert_eq!(proj_off.vertex_pixel_snap, [0.0; 4]);

    // Explicit `Some(PixelUpscaleFilter::Nearest)` overrides the project filter while keeping project snap.
    let nearest = default_cam.with_upscale_filter(Some(PixelUpscaleFilter::Nearest));
    let proj_nearest = resolve_camera_2d_projection(&nearest, pos, &screen, &settings);
    assert_eq!(proj_nearest.pixel_snap_mode, PixelSnapMode::Vertex);
    assert_eq!(proj_nearest.upscale_filter, PixelUpscaleFilter::Nearest);
    assert!(approx_eq(proj_nearest.vertex_pixel_snap[2], 0.01));

    // Explicit `Some(PixelSnapMode::Transform)` snaps origin without vertex snapping.
    let transform_only = default_cam.with_pixel_snap_mode(Some(PixelSnapMode::Transform));
    let proj_tx = resolve_camera_2d_projection(&transform_only, pos, &screen, &settings);
    assert_eq!(proj_tx.pixel_snap_mode, PixelSnapMode::Transform);
    assert!(vec2_approx_eq(proj_tx.center, Vec2::ZERO));
    assert_eq!(proj_tx.vertex_pixel_snap, [0.0; 4]);
}

#[test]
fn a_camera_keeps_its_values_when_it_refuses_new_ones() {
    let mut camera = Camera2D::default();
    for bad in [
        Vector2Int::ZERO,
        Vector2Int::new(0, 180),
        Vector2Int::new(320, 0),
        Vector2Int::new(-4, 180),
    ] {
        assert_eq!(
            camera.set_reference_resolution(bad),
            Err(Camera2DError::ReferenceResolutionOutOfRange)
        );
        assert_eq!(
            Camera2D::default().with_reference_resolution(bad),
            Err(Camera2DError::ReferenceResolutionOutOfRange)
        );
    }
    for bad in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert_eq!(camera.set_zoom(bad), Err(Camera2DError::ZoomOutOfRange));
        assert_eq!(Camera2D::default().with_zoom(bad), Err(Camera2DError::ZoomOutOfRange));
    }
    let outside = acacia_render::CameraViewport {
        x: 0.5,
        ..acacia_render::CameraViewport::FULL
    };
    assert_eq!(camera.set_viewport(outside), Err(Camera2DError::ViewportOutOfRange));
    assert_eq!(
        Camera2D::default().with_viewport(outside),
        Err(Camera2DError::ViewportOutOfRange)
    );
    assert_eq!(camera, Camera2D::default());

    let resolution = Vector2Int::new(1, i32::MAX);
    camera
        .set_reference_resolution(resolution)
        .expect("valid reference resolution");
    assert_eq!(camera.reference_resolution(), resolution);
}

#[test]
fn smooth_camera_overscans_virtual_target_and_keeps_visible_projection_continuous() {
    let settings = Render2DSettings::from_ppu(PixelsPerUnit::new(16.0));
    let screen = ScreenSize::new(1280, 720);
    let cam = Camera2D::default()
        .with_scaling_mode(PixelScalingMode::PixelPerfectViewport)
        .with_reference_resolution(Vector2Int::new(320, 180))
        .expect("valid reference resolution")
        .with_upscale_filter(Some(PixelUpscaleFilter::SharpBilinear))
        .with_smooth_camera(true);
    assert_eq!(cam.upscale_filter(), Some(PixelUpscaleFilter::SharpBilinear));
    assert!(cam.smooth_camera());

    let step = 1.0 / settings.ppu.value();
    for sample in -16..=16 {
        let cam_pos = Vec2::new(sample as f32 * 0.125 * step, sample as f32 * -0.075 * step);
        let proj = resolve_camera_2d_projection(&cam, cam_pos, &screen, &settings);
        assert_eq!(proj.render_extent, Some((322, 182)));
        assert_eq!(proj.visible_center, cam_pos);
        assert_eq!(proj.visible_half_extents, (10.0, 5.625));

        // Every texel edge of the overscanned render target lands on an exact integer multiple of `step`.
        let render_min_x = proj.center.x - proj.half_extents.0;
        let render_min_y = proj.center.y - proj.half_extents.1;
        assert!(approx_eq(render_min_x, (render_min_x / step).round() * step));
        assert!(approx_eq(render_min_y, (render_min_y / step).round() * step));

        // `upscale_source_uv` maps [0, 1]^2 of the visible viewport onto the exact world rect
        // `[cam_pos - visible_half_extents, cam_pos + visible_half_extents]`.
        let render_w = 2.0 * proj.half_extents.0;
        let render_h = 2.0 * proj.half_extents.1;
        let render_max_y = proj.center.y + proj.half_extents.1;
        let world_left = render_min_x + proj.upscale_source_uv[0] * render_w;
        let world_right = render_min_x + proj.upscale_source_uv[2] * render_w;
        let world_top = render_max_y - proj.upscale_source_uv[1] * render_h;
        let world_bottom = render_max_y - proj.upscale_source_uv[3] * render_h;
        assert!(approx_eq(world_left, cam_pos.x - 10.0));
        assert!(approx_eq(world_right, cam_pos.x + 10.0));
        assert!(approx_eq(world_top, cam_pos.y + 5.625));
        assert!(approx_eq(world_bottom, cam_pos.y - 5.625));

        // Public world/screen helpers and fit_zoom track the visible `(320, 180)` window, not the overscan.
        let center_px = world_to_screen(&cam, cam_pos, cam_pos, &screen, &settings);
        assert!(vec2_approx_eq(center_px, Vec2::new(640.0, 360.0)));
        assert_eq!(cam.fit_zoom(Vector2::new(20.0, 11.25), &screen, &settings), Some(1.0));
    }
}

#[test]
fn camera2d_renderer_accessors_treat_nil_as_default() {
    use acacia_core::{AssetId, AssetRef};

    let mut cam = Camera2D::default();
    assert_eq!(cam.renderer(), AssetRef::nil());
    let id = AssetId::from_stable_name("camera2d.test.renderer");
    cam.set_renderer(AssetRef::new(id));
    assert_eq!(cam.renderer(), AssetRef::new(id));
    cam.set_renderer(AssetRef::nil());
    assert_eq!(cam.renderer(), AssetRef::nil());
    let built = Camera2D::default().with_renderer(AssetRef::new(id));
    assert_eq!(built.renderer(), AssetRef::new(id));
}

#[test]
fn target_texture_accepts_render_targets_and_refuses_asset_and_runtime_kinds() {
    use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
    use acacia_core::{AssetId, TextureKind, TextureRef};
    use acacia_render::TargetTextureError;

    let render = texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(7));
    let render_asset = texture_ref_from_parts(TextureRefParts::RenderTexture(AssetId::new()));
    let image_asset = texture_ref_from_parts(TextureRefParts::Texture(AssetId::new()));
    let runtime = texture_ref_from_parts(TextureRefParts::RuntimeTexture(9));

    let mut cam = Camera2D::default().with_target_texture(render).unwrap();
    assert_eq!(cam.target_texture(), render);
    cam.set_target_texture(render_asset).unwrap();
    assert_eq!(cam.target_texture(), render_asset);
    cam.set_target_texture(TextureRef::nil()).unwrap();
    assert_eq!(cam.target_texture(), TextureRef::nil());

    assert_eq!(
        cam.set_target_texture(image_asset),
        Err(TargetTextureError::UnsupportedKind(TextureKind::Texture))
    );
    assert_eq!(
        cam.set_target_texture(runtime),
        Err(TargetTextureError::UnsupportedKind(TextureKind::RuntimeTexture))
    );
    assert_eq!(cam.target_texture(), TextureRef::nil());
}

#[path = "viewport.rs"]
mod viewport;

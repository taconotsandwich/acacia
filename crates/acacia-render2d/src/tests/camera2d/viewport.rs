use super::*;
use acacia_core::Vector2;
use acacia_core::engine::{ToGlam, ToScript};

#[test]
fn offset_viewport_projects_camera_to_its_center_and_limits_visible_world() {
    let camera = Camera2D {
        viewport: [0.25, 0.125, 0.5, 0.5],
        zoom: 2.0,
        ..Default::default()
    };
    let screen = ScreenSize::new(800, 640);
    let settings = Render2DSettings::from_ppu(PixelsPerUnit(100.0));
    let position = Vec2::new(12.0, 7.0);
    assert_eq!(
        world_to_screen(&camera, position, position, &screen, &settings),
        Vec2::new(400.0, 240.0)
    );
    let rect = viewport_rect(&camera, position, &screen, &settings);
    assert!(vec2_approx_eq(rect.min().to_glam(), Vec2::new(11.0, 6.2)));
    assert!(vec2_approx_eq(rect.max().to_glam(), Vec2::new(13.0, 7.8)));
    assert!(vec2_approx_eq(
        screen_to_world(&camera, position, Vec2::new(200.0, 80.0), &screen, &settings),
        Vec2::new(11.0, 7.8)
    ));
    assert!(vec2_approx_eq(
        screen_to_world(&camera, position, Vec2::new(600.0, 400.0), &screen, &settings),
        Vec2::new(13.0, 6.2)
    ));
}

#[test]
fn projection_uniform_and_queries_use_the_same_pixel_rounded_rectangle() {
    let camera = Camera2D {
        viewport: [0.1735, 0.201, 0.653, 0.553],
        ..Default::default()
    };
    let settings = Render2DSettings::from_ppu(PixelsPerUnit(16.0));
    let position = Vec2::new(4.0, -9.0);
    for screen in [ScreenSize::new(1470, 810), ScreenSize::new(2940, 1620)] {
        let pixels = acacia_render::engine::viewport_pixel_rect(camera.viewport(), screen.width(), screen.height());
        let vp = crate::view_uniform::build_view_projection(&camera, position, &screen, &settings);
        for ndc in [Vec2::ZERO, Vec2::new(-1.0, 1.0), Vec2::new(1.0, -1.0)] {
            let expected_screen = Vec2::new(
                pixels.x as f32 + (ndc.x + 1.0) * 0.5 * pixels.width as f32,
                pixels.y as f32 + (1.0 - ndc.y) * 0.5 * pixels.height as f32,
            );
            let point = screen_to_world(&camera, position, expected_screen, &screen, &settings);
            let clip = vp * point.extend(0.0).extend(1.0);
            assert!(vec2_approx_eq(clip.truncate().truncate(), ndc));
            assert!((world_to_screen(&camera, position, point, &screen, &settings) - expected_screen).length() < 0.001);
        }
    }
}

#[test]
fn fitting_keeps_world_extent_constant_across_retina_and_fractional_dpi() {
    let world_size = Vec2::new(5.12, 3.84);
    let settings = Render2DSettings::from_ppu(PixelsPerUnit(100.0));
    for (width, height, expected_zoom) in [(1024, 768, 1.0), (1280, 960, 1.25), (2048, 1536, 2.0)] {
        let screen = ScreenSize::new(width, height);
        let mut camera = Camera2D {
            viewport: [0.25, 0.25, 0.5, 0.5],
            zoom: 17.0,
            ..Default::default()
        };
        camera.zoom = camera.fit_zoom(world_size.to_script(), &screen, &settings).unwrap();
        assert!(approx_eq(camera.zoom, expected_zoom));
        let rect = viewport_rect(&camera, Vec2::ZERO, &screen, &settings);
        assert!(vec2_approx_eq((rect.max() - rect.min()).to_glam(), world_size));
    }
}

#[test]
fn fitting_contains_wider_content_and_recalculates_after_resize() {
    let mut camera = Camera2D::default();
    let settings = Render2DSettings::from_ppu(PixelsPerUnit(100.0));
    let world_size = Vec2::new(10.0, 4.0);
    for screen in [ScreenSize::new(1000, 500), ScreenSize::new(500, 1000)] {
        camera.zoom = camera.fit_zoom(world_size.to_script(), &screen, &settings).unwrap();
        let size = viewport_rect(&camera, Vec2::ZERO, &screen, &settings).max() * 2.0;
        assert!(size.x >= world_size.x && size.y >= world_size.y);
        assert!(approx_eq(size.x, world_size.x) || approx_eq(size.y, world_size.y));
    }
    assert!(approx_eq(camera.zoom, 0.5));
}

#[test]
fn fitting_rejects_invalid_extents_and_density() {
    let camera = Camera2D::default();
    let screen = ScreenSize::new(800, 600);
    let settings_100 = Render2DSettings::from_ppu(PixelsPerUnit(100.0));
    for size in [
        Vec2::ZERO,
        Vec2::new(-1.0, 1.0),
        Vec2::splat(f32::NAN),
        Vec2::splat(f32::INFINITY),
    ] {
        assert!(camera.fit_zoom(size.to_script(), &screen, &settings_100).is_none());
    }
    for ppu in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert!(
            camera
                .fit_zoom(Vector2::ONE, &screen, &Render2DSettings::from_ppu(PixelsPerUnit(ppu)))
                .is_none()
        );
    }
    assert!(
        camera
            .fit_zoom(Vector2::ONE, &ScreenSize::new(0, 600), &settings_100)
            .is_none()
    );
}

#[test]
fn fitting_tall_content_uses_the_viewport_height() {
    let mut camera = Camera2D {
        viewport: [0.25, 0.25, 0.5, 0.5],
        ..Default::default()
    };
    let screen = ScreenSize::new(800, 600);
    let settings = Render2DSettings::from_ppu(PixelsPerUnit(25.0));
    camera.zoom = camera.fit_zoom(Vector2::new(4.0, 12.0), &screen, &settings).unwrap();

    assert_eq!(camera.zoom, 1.0);
    let bounds = viewport_rect(&camera, Vec2::ZERO, &screen, &settings);
    assert_eq!(bounds.min(), Vector2::new(-8.0, -6.0));
    assert_eq!(bounds.max(), Vector2::new(8.0, 6.0));
}

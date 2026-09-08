use super::*;

#[test]
fn offset_viewport_projects_camera_to_its_center_and_limits_visible_world() {
    let camera = Camera2D {
        viewport: [0.25, 0.125, 0.5, 0.5],
        zoom: 2.0,
        ..Default::default()
    };
    let screen = ScreenSize {
        width: 800,
        height: 640,
    };
    let ppu = PixelsPerUnit(100.0);
    let position = Vec2::new(12.0, 7.0);
    assert_eq!(
        world_to_screen(&camera, position, position, &screen, &ppu),
        Vec2::new(400.0, 240.0)
    );
    let rect = viewport_rect(&camera, position, &screen, &ppu);
    assert!(vec2_approx_eq(rect.min, Vec2::new(11.0, 6.2)));
    assert!(vec2_approx_eq(rect.max, Vec2::new(13.0, 7.8)));
    assert!(vec2_approx_eq(
        screen_to_world(&camera, position, Vec2::new(200.0, 80.0), &screen, &ppu),
        Vec2::new(11.0, 7.8)
    ));
    assert!(vec2_approx_eq(
        screen_to_world(&camera, position, Vec2::new(600.0, 400.0), &screen, &ppu),
        Vec2::new(13.0, 6.2)
    ));
}

#[test]
fn projection_uniform_and_queries_use_the_same_pixel_rounded_rectangle() {
    let camera = Camera2D {
        viewport: [0.1735, 0.201, 0.653, 0.553],
        ..Default::default()
    };
    let ppu = PixelsPerUnit(16.0);
    let position = Vec2::new(4.0, -9.0);
    for screen in [
        ScreenSize {
            width: 1470,
            height: 810,
        },
        ScreenSize {
            width: 2940,
            height: 1620,
        },
    ] {
        let pixels = camera.viewport().pixel_rect(screen.width, screen.height);
        let vp = crate::view_uniform::build_view_projection(&camera, position, &screen, &ppu);
        for ndc in [Vec2::ZERO, Vec2::new(-1.0, 1.0), Vec2::new(1.0, -1.0)] {
            let expected_screen = Vec2::new(
                pixels.x as f32 + (ndc.x + 1.0) * 0.5 * pixels.width as f32,
                pixels.y as f32 + (1.0 - ndc.y) * 0.5 * pixels.height as f32,
            );
            let point = screen_to_world(&camera, position, expected_screen, &screen, &ppu);
            let clip = vp * point.extend(0.0).extend(1.0);
            assert!(vec2_approx_eq(clip.truncate().truncate(), ndc));
            assert!(
                (world_to_screen(&camera, position, point, &screen, &ppu) - expected_screen)
                    .length()
                    < 0.001
            );
        }
    }
}

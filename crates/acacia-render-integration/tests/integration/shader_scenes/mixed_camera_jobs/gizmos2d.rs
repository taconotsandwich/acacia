use acacia_core::{Color, Vector2};
use acacia_gizmos::{GizmoDepthMode, GizmoMarkerShape, Gizmos2D};
use acacia_render::CameraClearMode;
use acacia_render2d::Camera2D;

use super::{Pixel, composed_mixed_app, look_at_z0_from_z111, pixel, render};
use crate::shader_scenes::render2d_frame::spawn_white_tile;

#[test]
fn a_composited_camera2d_layer_draws_gizmos2d_through_camera2d_not_camera3d() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for camera2d_jobs in [false, true] {
        let mode = if camera2d_jobs {
            "interleaved Camera2D job"
        } else {
            "composited Camera2D layer"
        };
        let (mut app, target, camera3d) = composed_mixed_app(&gpu, false, &[], camera2d_jobs, 1);
        // Perspective Camera3D spans [-64, 64] at z = 0 (2 world units/px):
        // world (16, 0, 0) projects to screen (40, 32).
        look_at_z0_from_z111(&mut app, camera3d);
        spawn_white_tile(&mut app, &gpu);
        // Camera2D at (32, 0) spans x in [0, 64] (1 world unit/px):
        // world (16, 0) projects to screen (16, 32), on the white tile.
        let camera2d = app.world.spawn();
        app.world.add_component(
            camera2d,
            Camera2D::default()
                .with_priority(1)
                .with_clear_mode(CameraClearMode::DontClear),
        );
        app.world.add_component(
            camera2d,
            acacia_ecs::Transform2D::identity()
                .with_local_position(Vector2::new(32.0, 0.0))
                .to_world(),
        );

        // Semi-transparent green marker: drawn once over white [255, 255, 255]
        // yields R/B ~188 in sRGB (0x = 255, 2x = ~137).
        {
            let mut gizmos = app.world.resource_mut::<Gizmos2D>();
            let mut overlay = gizmos.with_depth_mode(GizmoDepthMode::Overlay);
            overlay.marker(
                Vector2::new(16.0, 0.0),
                10.0,
                GizmoMarkerShape::Square,
                Color::new(0.0, 1.0, 0.0, 0.5),
            );
        }

        let pixels = render(&mut app, &target, &gpu);
        let on_sprite = pixel(&pixels, 16);
        let at_3d_projection = pixel(&pixels, 40);
        assert!(
            on_sprite[1] > 240 && (170..=205).contains(&on_sprite[0]) && (170..=205).contains(&on_sprite[2]),
            "{mode}: Overlay Gizmos2D marker must blend once on sprite at (16, 32), got {on_sprite:?}"
        );
        assert!(
            Pixel::Reddish.matches(at_3d_projection),
            "{mode}: Camera3D must not project Gizmos2D marker to (40, 32), got {at_3d_projection:?}"
        );
    }
}

#[test]
fn a_camera3d_without_camera2d_draws_no_gizmos2d() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for camera2d_jobs in [false, true] {
        let mode = if camera2d_jobs {
            "interleaved jobs without Camera2D"
        } else {
            "composited layer without Camera2D"
        };
        let (mut app, target, camera3d) = composed_mixed_app(&gpu, false, &[], camera2d_jobs, 1);
        look_at_z0_from_z111(&mut app, camera3d);
        {
            let mut gizmos = app.world.resource_mut::<Gizmos2D>();
            gizmos.marker(
                Vector2::ZERO,
                16.0,
                GizmoMarkerShape::Square,
                Color::new(0.0, 1.0, 0.0, 1.0),
            );
            let mut overlay = gizmos.with_depth_mode(GizmoDepthMode::Overlay);
            overlay.marker(
                Vector2::ZERO,
                16.0,
                GizmoMarkerShape::Square,
                Color::new(0.0, 1.0, 0.0, 1.0),
            );
        }

        let pixels = render(&mut app, &target, &gpu);
        let center = pixel(&pixels, 32);
        assert!(
            Pixel::Reddish.matches(center),
            "{mode}: Camera3D without any Camera2D must draw no Gizmos2D at (32, 32), got {center:?}"
        );
    }
}

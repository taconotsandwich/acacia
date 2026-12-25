use glam::{Mat4, Vec3, Vec4};

use super::*;

fn screen_pixel(matrix: Mat4, viewport: CameraViewportPixels, gx: f32, gy: f32) -> [f32; 2] {
    let clip = matrix * Vec4::new(gx, gy, 0.0, 1.0);
    let ndc_x = clip.x / clip.w;
    let ndc_y = clip.y / clip.w;
    [
        viewport.x as f32 + (ndc_x * 0.5 + 0.5) * viewport.width as f32,
        viewport.y as f32 + (-ndc_y * 0.5 + 0.5) * viewport.height as f32,
    ]
}

#[test]
fn snaps_axis_aligned_orthographic_origin_to_whole_target_pixels_at_1x_and_2x() {
    let viewport = CameraViewportPixels {
        x: 16,
        y: 8,
        width: 128,
        height: 64,
    };
    for zoom in [1.0_f32, 2.0_f32] {
        let scale = Mat4::from_cols_array(&[
            zoom / 64.0,
            0.0,
            0.0,
            0.0,
            0.0,
            -zoom / 32.0,
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
            0.0,
            0.37 / 64.0,
            -0.21 / 32.0,
            0.0,
            1.0,
        ]);
        let snapped = snap_world_text_matrix(scale, viewport);
        for (gx, gy) in [(0.0, 0.0), (7.0, 1.0), (14.0, 9.0)] {
            let [px, py] = screen_pixel(snapped, viewport, gx, gy);
            assert!(
                (px - px.round()).abs() < 1.0e-4 && (py - py.round()).abs() < 1.0e-4,
                "zoom {zoom} corner ({gx}, {gy}) landed on fractional pixel ({px}, {py})"
            );
        }
    }
}

#[test]
fn leaves_rotated_and_perspective_matrices_unchanged() {
    let viewport = CameraViewportPixels {
        x: 0,
        y: 0,
        width: 128,
        height: 128,
    };
    let rotated = Mat4::from_rotation_z(0.35) * Mat4::from_translation(Vec3::new(0.13, -0.27, 0.0));
    assert_eq!(snap_world_text_matrix(rotated, viewport), rotated);

    let mut perspective = Mat4::from_translation(Vec3::new(0.13, -0.27, 0.0));
    perspective.x_axis.w = 0.25;
    assert_eq!(snap_world_text_matrix(perspective, viewport), perspective);
}

#[test]
fn raster_mode_from_raw_accepts_known_ordinals_only() {
    assert_eq!(raster_mode_from_raw(0), Some(GlyphRasterMode::Smooth));
    assert_eq!(raster_mode_from_raw(1), Some(GlyphRasterMode::Sdf));
    assert_eq!(raster_mode_from_raw(2), Some(GlyphRasterMode::Pixel));
    assert_eq!(raster_mode_from_raw(3), None);
}

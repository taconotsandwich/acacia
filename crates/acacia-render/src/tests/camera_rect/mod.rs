use super::*;

#[test]
fn camera_pass_rect_maps_the_camera_viewport_into_the_pass_target() {
    let right_half = CameraViewportPixels {
        x: 32,
        y: 0,
        width: 32,
        height: 64,
    };
    let rect = |x, y, width, height| CameraViewportPixels { x, y, width, height };

    assert_eq!(camera_pass_rect(right_half, (0, 0, 64, 64), None), Some(right_half));
    assert_eq!(
        camera_pass_rect(right_half, (0, 0, 64, 64), Some((32, 32))),
        Some(rect(16, 0, 16, 32))
    );
    assert_eq!(
        camera_pass_rect(right_half, (32, 0, 32, 64), Some((32, 64))),
        Some(rect(0, 0, 32, 64))
    );
    assert_eq!(
        camera_pass_rect(rect(0, 0, 16, 16), (32, 0, 32, 64), Some((32, 64))),
        None
    );
    assert_eq!(
        camera_pass_rect(rect(0, 0, 64, 64), (0, 8, 64, 48), None),
        Some(rect(0, 8, 64, 48))
    );
    assert_eq!(camera_pass_rect(rect(0, 0, 16, 16), (32, 0, 32, 64), None), None);
}

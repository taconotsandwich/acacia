use ash::vk;

use super::validate_picture_extent;

#[test]
fn validate_picture_extent_accepts_exact_bounds_and_rejects_outside() {
    let min = vk::Extent2D { width: 64, height: 64 };
    let max = vk::Extent2D {
        width: 256,
        height: 256,
    };
    validate_picture_extent(min, min, max).expect("exact minimum extent is accepted");
    validate_picture_extent(max, min, max).expect("exact maximum extent is accepted");
    assert!(validate_picture_extent(vk::Extent2D { width: 63, height: 64 }, min, max).is_err());
    assert!(validate_picture_extent(vk::Extent2D { width: 64, height: 63 }, min, max).is_err());
}

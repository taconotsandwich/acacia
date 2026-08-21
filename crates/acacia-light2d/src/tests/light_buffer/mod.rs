use super::*;
use bytemuck::Zeroable;

#[test]
fn gpu_light2d_size() {
    assert_eq!(std::mem::size_of::<GpuLight2D>(), 64);
}

#[test]
fn gpu_light2d_alignment() {
    assert_eq!(std::mem::align_of::<GpuLight2D>(), 4);
}

#[test]
fn gpu_light2d_zeroed_is_valid() {
    let light = GpuLight2D::zeroed();
    assert_eq!(light.position_range, [0.0; 4]);
    assert_eq!(light.direction_type, [0.0; 4]);
    assert_eq!(light.color_intensity, [0.0; 4]);
    assert_eq!(light.spot_angles, [0.0; 4]);
}

#[test]
fn buffer_size_fits_max_lights() {
    assert_eq!(BUFFER_SIZE, 16 + 256 * 64);
}

#[test]
fn type_constants_match_wgsl() {
    assert_eq!(LIGHT_2D_TYPE_AMBIENT, 0.0);
    assert_eq!(LIGHT_2D_TYPE_DIRECTIONAL, 1.0);
    assert_eq!(LIGHT_2D_TYPE_POINT, 2.0);
}

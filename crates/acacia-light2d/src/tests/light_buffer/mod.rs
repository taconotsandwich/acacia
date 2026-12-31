use super::*;
use bytemuck::Zeroable;

#[test]
fn gpu_light2d_size() {
    assert_eq!(std::mem::size_of::<GpuLight2D>(), 144);
    assert_eq!(std::mem::offset_of!(GpuLight2D, position_range), 0);
    assert_eq!(std::mem::offset_of!(GpuLight2D, direction_type), 16);
    assert_eq!(std::mem::offset_of!(GpuLight2D, color_intensity), 32);
    assert_eq!(std::mem::offset_of!(GpuLight2D, spot_angles), 48);
    assert_eq!(std::mem::offset_of!(GpuLight2D, shadow_cone), 64);
    assert_eq!(std::mem::offset_of!(GpuLight2D, target_layers_lo), 80);
    assert_eq!(std::mem::offset_of!(GpuLight2D, target_layers_hi), 96);
    assert_eq!(std::mem::offset_of!(GpuLight2D, cookie_axis), 112);
    assert_eq!(std::mem::offset_of!(GpuLight2D, cookie_uv_rect), 128);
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
    assert_eq!(light.shadow_cone, [0.0; 4]);
    assert_eq!(light.target_layers_lo, [0; 4]);
    assert_eq!(light.target_layers_hi, [0; 4]);
    assert_eq!(light.cookie_axis, [0.0; 4]);
    assert_eq!(light.cookie_uv_rect, [0.0; 4]);
}

#[test]
fn header_is_one_vec4() {
    assert_eq!(HEADER_SIZE, 16);
}

#[test]
fn type_constants_match_wgsl() {
    assert_eq!(LIGHT_2D_TYPE_AMBIENT, 0.0);
    assert_eq!(LIGHT_2D_TYPE_DIRECTIONAL, 1.0);
    assert_eq!(LIGHT_2D_TYPE_POINT, 2.0);
    assert_eq!(LIGHT_2D_TYPE_SPOT, 3.0);
}

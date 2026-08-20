use super::*;
use bytemuck::Zeroable;

#[test]
fn gpu_light_size() {
    assert_eq!(std::mem::size_of::<GpuLight3D>(), 64);
}

#[test]
fn gpu_light_alignment() {
    assert_eq!(std::mem::align_of::<GpuLight3D>(), 4);
}

#[test]
fn gpu_light_zeroed_is_valid() {
    let light = GpuLight3D::zeroed();
    assert_eq!(light.position_range, [0.0; 4]);
    assert_eq!(light.direction_type, [0.0; 4]);
    assert_eq!(light.color_intensity, [0.0; 4]);
    assert_eq!(light.spot_angles, [0.0; 4]);
}

#[test]
fn gpu_light_shadow_metadata_uses_spot_angle_tail() {
    let light = GpuLight3D::zeroed().with_shadow_slot(7, 6);
    assert_eq!(light.spot_angles[2], 7.0);
    assert_eq!(light.spot_angles[3], 6.0);

    let light = light.without_shadow();
    assert_eq!(light.spot_angles[2], SHADOW_SLOT_DISABLED);
    assert_eq!(light.spot_angles[3], 0.0);
}

#[test]
fn buffer_size_fits_max_lights() {
    assert_eq!(BUFFER_SIZE, 16 + 256 * 64);
}

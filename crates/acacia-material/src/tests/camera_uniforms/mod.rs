use super::*;

#[test]
fn camera_uniforms_size() {
    assert_eq!(std::mem::size_of::<CameraUniforms>(), 448);
}

#[test]
fn camera_uniforms_alignment() {
    assert_eq!(std::mem::size_of::<CameraUniforms>() % 16, 0);
}

#[test]
fn camera_uniforms_zeroed_is_valid() {
    use bytemuck::Zeroable;
    let uniforms = CameraUniforms::zeroed();
    assert_eq!(uniforms.near, 0.0);
    assert_eq!(uniforms.far, 0.0);
}

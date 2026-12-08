use super::*;
use glam::Vec3;

#[test]
fn camera_and_spot_clamping_handle_invalid_values() {
    assert_eq!(clamp_camera_aspect(None), 16.0 / 9.0);
    assert_eq!(clamp_camera_aspect(Some(-1.0)), 16.0 / 9.0);
    assert_eq!(clamp_camera_aspect(Some(f32::NAN)), 16.0 / 9.0);
    assert_eq!(clamp_camera_aspect(Some(1.5)), 1.5);

    assert_eq!(clamp_camera_fov_deg(0.0), 60.0);
    assert_eq!(clamp_camera_fov_deg(f32::INFINITY), 60.0);
    assert_eq!(clamp_camera_fov_deg(0.5), 1.0);
    assert_eq!(clamp_camera_fov_deg(250.0), 179.0);

    assert_eq!(clamp_camera_far(Some(0.5), 1.0), 1000.0);
    assert_eq!(clamp_camera_far(Some(2.0), 1.0), 2.0);
    assert_eq!(clamp_camera_far(Some(1.0001), 1.0), 1.0 + 0.001);

    let (inner, outer) = clamp_spot_cone_deg(90.0, 45.0);
    assert!((inner - 45.0f32.to_radians()).abs() < 1e-6);
    assert!((outer - 45.0f32.to_radians()).abs() < 1e-6);
}

#[test]
fn compute_bind_correction_returns_relative_transforms() {
    let skel_ibm = Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0));
    let mesh_ibm = Mat4::from_translation(Vec3::new(4.0, 6.0, 8.0));
    let out = compute_bind_correction(&[skel_ibm, Mat4::IDENTITY], [(0u16, mesh_ibm)]);
    assert_eq!(out.len(), 2);
    assert!(!out[0].abs_diff_eq(Mat4::IDENTITY, 1e-5));
    assert!(out[0].abs_diff_eq(skel_ibm.inverse() * mesh_ibm, 1e-6));
    assert_eq!(out[1], Mat4::IDENTITY);
}

#[test]
fn bind_override_slot_maps_override_id_to_texture_binding() {
    let mut doc = ModelDocument::default();
    let mut by_asset = HashMap::new();
    assert!(doc.bind_override_slot(&mut by_asset, None).is_none());

    let asset = acacia_core::AssetId::new();
    let bound = doc.bind_override_slot(&mut by_asset, Some(asset));
    assert!(matches!(bound, Some((Some(TextureBinding::Texture(0)), None))));
}

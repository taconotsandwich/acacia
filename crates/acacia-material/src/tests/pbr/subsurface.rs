use super::*;
use crate::{DiffusionProfile, DiffusionProfileTable};
use acacia_core::AssetId;
use acacia_loader::Handle;

#[test]
fn profile_readiness_and_retirement_refresh_the_material_binding() {
    let profile = Handle::<DiffusionProfile>::new(AssetId::new());
    let mut material = PbrMaterial {
        diffusion_profile: Some(profile.clone()),
        subsurface_mask: 0.625,
        subsurface_thickness: 0.25,
        ..Default::default()
    };
    let mut table = DiffusionProfileTable::new();
    assert_eq!(
        material.resolved_uniforms(0, Some(&table)).texture_flags[2..],
        [0, 0]
    );
    let slot = table.insert(profile.id(), DiffusionProfile::default());
    let uniforms = material.resolved_uniforms(0, Some(&table));
    assert_eq!(uniforms.texture_flags[2], u32::from(slot));
    assert_eq!(uniforms.texture_flags[3], 0);
    assert_eq!(uniforms.subsurface_mask, material.subsurface_mask);
    assert_eq!(uniforms.subsurface_thickness, material.subsurface_thickness);
    material.subsurface_mask = 0.12345679;
    material.subsurface_thickness = 0.9876543;
    let precise = material.resolved_uniforms(0, Some(&table));
    assert_eq!(precise.subsurface_mask, material.subsurface_mask);
    assert_eq!(precise.subsurface_thickness, material.subsurface_thickness);
    table.remove(profile.id());
    assert_eq!(
        material.resolved_uniforms(0, Some(&table)).texture_flags[2..],
        [0, 0]
    );
}

#[test]
fn subsurface_scalars_use_only_the_existing_uniform_padding() {
    use std::mem::{offset_of, size_of};
    assert_eq!(size_of::<crate::PbrMaterialUniforms>(), 208);
    assert_eq!(offset_of!(crate::PbrMaterialUniforms, cornea_ior), 192);
    assert_eq!(offset_of!(crate::PbrMaterialUniforms, iris_depth), 196);
    assert_eq!(offset_of!(crate::PbrMaterialUniforms, subsurface_mask), 200);
    assert_eq!(
        offset_of!(crate::PbrMaterialUniforms, subsurface_thickness),
        204
    );
    let ordinary = PbrMaterial::default().to_uniforms();
    assert_eq!(
        [ordinary.subsurface_mask, ordinary.subsurface_thickness],
        [0.0; 2]
    );
    assert_eq!(ordinary.texture_flags[2..], [0, 0]);
}

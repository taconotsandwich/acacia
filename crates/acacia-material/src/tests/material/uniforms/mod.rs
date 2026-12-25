use acacia_core::{AssetId, Color};
use acacia_gpu::{GpuSamplerId, GpuTextureId};
use acacia_image::Texture;
use acacia_loader::Handle;

use super::*;
use crate::engine::MaterialEngine;
use crate::material::{
    LitTextureBindings, PbrTextureBindings, ResolvedTextureBinding, StylizedTextureBindings, UnlitTextureBindings,
};
use crate::{DiffusionProfile, DiffusionProfileTable};

fn binding(ready: bool) -> ResolvedTextureBinding {
    ResolvedTextureBinding {
        texture: GpuTextureId::from_parts(1, 1).unwrap(),
        sampler: GpuSamplerId::from_parts(1, 1).unwrap(),
        ready,
    }
}

fn pbr_bindings(ready: &[usize]) -> MaterialTextureBindings {
    let slot = |index| binding(ready.contains(&index));
    MaterialTextureBindings::Pbr(PbrTextureBindings {
        base: slot(0),
        normal: slot(1),
        metallic_roughness: slot(2),
        emissive: slot(3),
        clearcoat: slot(4),
        clearcoat_normal: slot(5),
        sheen_color: slot(6),
        specular: slot(7),
        transmission: slot(8),
        anisotropy: slot(9),
    })
}

fn stylized_bindings(ready: &[usize]) -> MaterialTextureBindings {
    let slot = |index| binding(ready.contains(&index));
    MaterialTextureBindings::Stylized(StylizedTextureBindings {
        base: slot(0),
        normal: slot(1),
        shade: slot(2),
        shade_mask: slot(3),
        matcap: slot(4),
        matcap_mask: slot(5),
        rim_mask: slot(6),
        outline_mask: slot(7),
    })
}

fn albedo() -> Option<Handle<Texture>> {
    Some(Handle::new(AssetId::new()))
}

#[test]
fn bytes_are_the_block_of_each_kind() {
    let unlit = UnlitMaterial::default().to_uniforms();
    let lit = LitMaterial::default().to_uniforms();
    let pbr = PbrMaterial::default().to_uniforms();
    let stylized = StylizedMaterial::default().to_uniforms();
    assert_eq!(MaterialUniforms::Unlit(unlit).bytes(), bytemuck::bytes_of(&unlit));
    assert_eq!(MaterialUniforms::Lit(lit).bytes(), bytemuck::bytes_of(&lit));
    assert_eq!(MaterialUniforms::Pbr(pbr).bytes(), bytemuck::bytes_of(&pbr));
    assert_eq!(
        MaterialUniforms::Stylized(stylized).bytes(),
        bytemuck::bytes_of(&stylized)
    );
}

/// Whether `channels` are the linear light of the sRGB color 1, 0.5, 0.25
/// and its alpha 0.5.
fn is_linear_tint(channels: [f32; 4]) -> bool {
    glam::Vec4::from_array(channels).abs_diff_eq(glam::Vec4::new(1.0, 0.214_041_14, 0.050_876_09, 0.5), 1e-6)
}

#[test]
fn every_kind_packs_its_srgb_colors_as_linear_light() {
    let tint = Color::new(1.0, 0.5, 0.25, 0.5);
    let unlit = UnlitMaterial::default().with_base_color(tint).to_uniforms();
    assert!(is_linear_tint(unlit.base_color), "{:?}", unlit.base_color);
    let lit = LitMaterial::default().with_base_color(tint).to_uniforms();
    assert!(is_linear_tint(lit.base_color), "{:?}", lit.base_color);
    let pbr = PbrMaterial::default()
        .with_base_color(tint)
        .with_emissive_color([1.0, 0.5, 0.25])
        .to_uniforms();
    assert!(is_linear_tint(pbr.base_color), "{:?}", pbr.base_color);
    // The emission is a plain number, linear as it stands.
    assert_eq!(pbr.emissive_color[..3], [1.0, 0.5, 0.25]);
    let stylized = StylizedMaterial::default()
        .with_base_color(tint)
        .with_shade_color(tint)
        .with_rim_color(tint)
        .with_outline_color(tint)
        .to_uniforms();
    for color in [
        stylized.base_color,
        stylized.shade_color,
        stylized.rim_color,
        stylized.outline_color,
    ] {
        assert!(is_linear_tint(color), "{color:?}");
    }
}

#[test]
fn a_new_stylized_material_shades_with_soft_violet_light() {
    let packed = StylizedMaterial::default().to_uniforms();
    for (color, light) in [
        (packed.shade_color, [0.72, 0.68, 0.82, 1.0]),
        (packed.rim_color, [0.85, 0.78, 1.0, 1.0]),
        (packed.outline_color, [0.025, 0.023, 0.032, 1.0]),
    ] {
        let close = glam::Vec4::from_array(color).abs_diff_eq(glam::Vec4::from_array(light), 1e-6);
        assert!(close, "{color:?} is not the light {light:?}");
    }
}

#[test]
fn unlit_flags_its_base_texture_only_once_ready() {
    let material = UnlitMaterial {
        base_color: Color::new(0.25, 0.5, 0.75, 1.0),
        albedo_texture: albedo(),
        uv_rotation: 0.5,
        ..Default::default()
    };
    for ready in [false, true] {
        let bindings = MaterialTextureBindings::Unlit(UnlitTextureBindings { base: binding(ready) });
        let Some(MaterialUniforms::Unlit(packed)) = material.gpu_uniforms(&bindings, None) else {
            panic!("an unlit block");
        };
        let mut expected = material.to_uniforms();
        expected.has_texture = u32::from(ready);
        assert_eq!(
            bytemuck::bytes_of(&packed),
            bytemuck::bytes_of(&expected),
            "ready {ready}"
        );
    }
}

#[test]
fn lit_flags_its_base_texture_only_once_ready() {
    let material = LitMaterial {
        albedo_texture: albedo(),
        shininess: 12.0,
        ..Default::default()
    };
    for ready in [false, true] {
        let bindings = MaterialTextureBindings::Lit(LitTextureBindings { base: binding(ready) });
        let Some(MaterialUniforms::Lit(packed)) = material.gpu_uniforms(&bindings, None) else {
            panic!("a lit block");
        };
        let mut expected = material.to_uniforms();
        expected.has_texture = u32::from(ready);
        assert_eq!(
            bytemuck::bytes_of(&packed),
            bytemuck::bytes_of(&expected),
            "ready {ready}"
        );
    }
}

#[test]
fn pbr_flags_its_ready_slots_and_its_diffusion_profile() {
    let mut material = PbrMaterial::default();
    let bindings = pbr_bindings(&[0, 1, 9]);
    let MaterialTextureBindings::Pbr(slots) = bindings else {
        unreachable!();
    };
    let Some(MaterialUniforms::Pbr(packed)) = material.gpu_uniforms(&bindings, None) else {
        panic!("a PBR block");
    };
    let expected = material.to_uniforms_with_texture_flags(slots.ready_mask());
    assert_eq!(bytemuck::bytes_of(&packed), bytemuck::bytes_of(&expected));

    let profile = Handle::<DiffusionProfile>::new(AssetId::new());
    material.diffusion_profile = Some(profile.clone());
    material.subsurface_mask = 0.5;
    let mut profiles = DiffusionProfileTable::new();
    let slot = profiles.insert(profile.id(), DiffusionProfile::default());
    let Some(MaterialUniforms::Pbr(packed)) = material.gpu_uniforms(&bindings, Some(&profiles)) else {
        panic!("a PBR block");
    };
    assert_ne!(slot, 0);
    assert_eq!(packed.texture_flags[2], u32::from(slot));
    assert_eq!(packed.subsurface_mask, 0.5);
}

#[test]
fn stylized_flags_its_ready_slots() {
    let material = StylizedMaterial::default();
    let bindings = stylized_bindings(&[0, 4, 7]);
    let MaterialTextureBindings::Stylized(slots) = bindings else {
        unreachable!();
    };
    let Some(MaterialUniforms::Stylized(packed)) = material.gpu_uniforms(&bindings, None) else {
        panic!("a stylized block");
    };
    let expected = material.to_uniforms_with_texture_flags(slots.ready_mask());
    assert_eq!(bytemuck::bytes_of(&packed), bytemuck::bytes_of(&expected));
}

#[test]
#[should_panic(expected = "PBR material received non-PBR texture bindings")]
fn pbr_refuses_texture_bindings_of_another_kind() {
    let _ = PbrMaterial::default().gpu_uniforms(&stylized_bindings(&[]), None);
}

#[test]
#[should_panic(expected = "stylized material received non-stylized texture bindings")]
fn stylized_refuses_texture_bindings_of_another_kind() {
    let _ = StylizedMaterial::default().gpu_uniforms(&pbr_bindings(&[]), None);
}

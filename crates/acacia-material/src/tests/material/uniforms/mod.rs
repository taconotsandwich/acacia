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

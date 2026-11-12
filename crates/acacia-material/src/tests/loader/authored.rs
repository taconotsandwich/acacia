use acacia_core::AssetRef;
use acacia_gpu::ShaderStages;
use acacia_image::Texture;
use acacia_shader::Shader;

use super::*;
use crate::{
    MaterialInstance, MaterialInstanceTexture, MaterialProperty, MaterialShader,
    MaterialTextureColorSpace,
};

fn bake_asset<T: serde::Serialize>(value: T) -> Vec<u8> {
    let value = acacia_binary::to_value(value).unwrap();
    acacia_binary::binary_value::encode(&value).unwrap()
}

#[test]
fn material_shader_loader_declares_shader_and_default_texture_dependencies() {
    let shader_id = AssetId::new();
    let texture_id = AssetId::new();
    let shader = MaterialShader {
        shader: AssetRef::<Shader>::new(shader_id),
        abi_digest: [1; 32],
        interface_digest: [2; 32],
        descriptor_digest: [3; 32],
        uniform_size: 0,
        uniform_visibility: ShaderStages::empty(),
        properties: vec![MaterialProperty::Texture2d {
            name: "albedo".to_string(),
            binding: 1,
            sampler_binding: 2,
            visibility: ShaderStages::FRAGMENT,
            color_space: MaterialTextureColorSpace::Srgb,
            default: AssetRef::<Texture>::new(texture_id),
        }],
        samplers: Vec::new(),
        passes: Vec::new(),
    };
    let mut ctx = LoadContext::new(AssetId::new());

    let loaded = MaterialShaderLoader
        .load(&bake_asset(&shader), &mut ctx)
        .unwrap();

    assert_eq!(loaded, shader);
    assert_eq!(ctx.dependencies, vec![shader_id, texture_id]);
}

#[test]
fn material_instance_loader_declares_shader_and_bound_texture_dependencies() {
    let shader_id = AssetId::new();
    let texture_id = AssetId::new();
    let instance = MaterialInstance {
        shader: AssetRef::new(shader_id),
        shader_descriptor_digest: [1; 32],
        value_digest: [2; 32],
        uniform_words: vec![1.0f32.to_bits()],
        textures: vec![MaterialInstanceTexture {
            name: "albedo".to_string(),
            binding: 1,
            sampler_binding: 2,
            color_space: MaterialTextureColorSpace::Srgb,
            texture: AssetRef::new(texture_id),
        }],
    };
    let mut ctx = LoadContext::new(AssetId::new());

    let loaded = MaterialInstanceLoader
        .load(&bake_asset(&instance), &mut ctx)
        .unwrap();

    assert_eq!(loaded, instance);
    assert_eq!(ctx.dependencies, vec![shader_id, texture_id]);
}

#[test]
fn authored_material_loaders_reject_unbuilt_payloads() {
    let mut ctx = LoadContext::new(AssetId::new());
    let shader = MaterialShader {
        shader: AssetRef::<Shader>::nil(),
        abi_digest: [0; 32],
        interface_digest: [0; 32],
        descriptor_digest: [0; 32],
        uniform_size: 0,
        uniform_visibility: ShaderStages::empty(),
        properties: Vec::new(),
        samplers: Vec::new(),
        passes: Vec::new(),
    };
    assert!(
        MaterialShaderLoader
            .load(&bake_asset(shader), &mut ctx)
            .is_err()
    );
}

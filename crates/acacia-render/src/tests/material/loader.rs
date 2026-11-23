use acacia_core::{AssetRef, TextureColorSpace};
use acacia_rhi::ShaderStages;
use acacia_shader::Shader;

use super::*;
use acacia_core::AssetId;
use acacia_loader::loader::{AssetLoader, LoadContext};

use super::{MaterialInstance, MaterialInstanceTexture, MaterialProperty, MaterialShader, MaterialTextureBinding};

fn bake_asset<T: serde::Serialize>(value: T) -> Vec<u8> {
    let value = acacia_binary::to_value(value).unwrap();
    acacia_binary::binary_value::encode(&value).unwrap()
}

#[test]
fn material_shader_loader_declares_shader_and_default_texture_dependencies() {
    let shader_id = AssetId::new();
    let texture_id = AssetId::new();
    let shader = MaterialShader {
        schema: crate::material::MATERIAL_SHADER_SCHEMA,
        shader: AssetRef::<Shader>::new(shader_id),
        abi_digest: [1; 32],
        interface_digest: [2; 32],
        descriptor_digest: [3; 32],
        uniform_size: 0,
        uniform_visibility: ShaderStages::empty(),
        properties: vec![MaterialProperty::texture_binding(
            "albedo",
            texture_id,
            MaterialTextureBinding {
                binding: 1,
                sampler_binding: 2,
                visibility: ShaderStages::FRAGMENT,
                color_space: TextureColorSpace::Srgb,
            },
        )],
        samplers: Vec::new(),
        render: crate::material::MaterialShaderRender::Passes { passes: Vec::new() },
    };
    let mut ctx = LoadContext::new(AssetId::new());

    let loaded = MaterialShaderLoader.load(&bake_asset(&shader), &mut ctx).unwrap();

    assert_eq!(loaded, shader);
    assert_eq!(ctx.dependencies, vec![shader_id, texture_id]);
}

#[test]
fn material_instance_loader_declares_shader_and_bound_texture_dependencies() {
    let shader_id = AssetId::new();
    let texture_id = AssetId::new();
    let instance = MaterialInstance {
        schema: crate::material::MATERIAL_INSTANCE_SCHEMA,
        surface: None,
        shader: AssetRef::new(shader_id),
        shader_descriptor_digest: [1; 32],
        value_digest: [2; 32],
        uniform_words: vec![1.0f32.to_bits()],
        textures: vec![MaterialInstanceTexture {
            name: "albedo".to_string(),
            binding: 1,
            sampler_binding: 2,
            color_space: TextureColorSpace::Srgb,
            texture: AssetRef::new(texture_id),
        }],
    };
    let mut ctx = LoadContext::new(AssetId::new());

    let loaded = MaterialInstanceLoader.load(&bake_asset(&instance), &mut ctx).unwrap();

    assert_eq!(loaded, instance);
    assert_eq!(ctx.dependencies, vec![shader_id, texture_id]);
}

#[test]
fn authored_material_loaders_reject_unbuilt_payloads() {
    let mut ctx = LoadContext::new(AssetId::new());
    let shader = MaterialShader {
        schema: crate::material::MATERIAL_SHADER_SCHEMA,
        shader: AssetRef::<Shader>::nil(),
        abi_digest: [0; 32],
        interface_digest: [0; 32],
        descriptor_digest: [0; 32],
        uniform_size: 0,
        uniform_visibility: ShaderStages::empty(),
        properties: Vec::new(),
        samplers: Vec::new(),
        render: crate::material::MaterialShaderRender::Passes { passes: Vec::new() },
    };
    assert!(MaterialShaderLoader.load(&bake_asset(shader), &mut ctx).is_err());
}

#[test]
fn material_shader_loader_rejects_old_schema_and_malformed_system_offsets() {
    let mut shader = MaterialShader {
        schema: 1,
        shader: AssetRef::new(AssetId::new()),
        abi_digest: [1; 32],
        interface_digest: [2; 32],
        descriptor_digest: [3; 32],
        uniform_size: 16,
        uniform_visibility: ShaderStages::FRAGMENT,
        properties: Vec::new(),
        samplers: Vec::new(),
        render: crate::material::MaterialShaderRender::Unlit {
            system_uniforms: crate::material::MaterialSystemUniforms {
                alpha_cutoff_offset: 0,
                double_sided_offset: 4,
            },
        },
    };
    let mut ctx = LoadContext::new(AssetId::new());
    assert!(MaterialShaderLoader.load(&bake_asset(&shader), &mut ctx).is_err());
    shader.schema = crate::material::MATERIAL_SHADER_SCHEMA;
    assert!(MaterialShaderLoader.load(&bake_asset(&shader), &mut ctx).is_ok());
    shader.render = crate::material::MaterialShaderRender::Unlit {
        system_uniforms: crate::material::MaterialSystemUniforms {
            alpha_cutoff_offset: 0,
            double_sided_offset: 16,
        },
    };
    assert!(MaterialShaderLoader.load(&bake_asset(&shader), &mut ctx).is_err());
}

#[test]
fn material_instance_loader_rejects_old_schema() {
    let mut instance = MaterialInstance {
        schema: 1,
        surface: None,
        shader: AssetRef::new(AssetId::new()),
        shader_descriptor_digest: [1; 32],
        value_digest: [2; 32],
        uniform_words: Vec::new(),
        textures: Vec::new(),
    };
    let mut ctx = LoadContext::new(AssetId::new());
    assert!(MaterialInstanceLoader.load(&bake_asset(&instance), &mut ctx).is_err());
    instance.schema = crate::material::MATERIAL_INSTANCE_SCHEMA;
    assert!(MaterialInstanceLoader.load(&bake_asset(&instance), &mut ctx).is_ok());
}

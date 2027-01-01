use std::collections::BTreeSet;

use acacia_core::{AssetRef, TextureColorSpace};
use acacia_rhi::ShaderStages;
use acacia_shader::VariantKey;
use acacia_value::Value;

use super::*;
use acacia_render::material::{
    MaterialBlendMode, MaterialCullMode, MaterialInstanceTexture, MaterialPass, MaterialPassTag, MaterialProperty,
    MaterialPropertyKind, MaterialShaderRender, MaterialTextureBinding, material_property_key,
};

fn asset() -> AuthoredMaterialAsset {
    let shader_id = AssetId::new();
    AuthoredMaterialAsset::new(
        Arc::new(acacia_render::engine::material_instance_from_data(
            acacia_render::engine::MaterialInstanceData {
                surface: None,
                shader: AssetRef::new(shader_id),
                shader_descriptor_digest: [3; 32],
                value_digest: [4; 32],
                uniform_words: Vec::new(),
                textures: Vec::new(),
            },
        )),
        Arc::new(MaterialShader {
            schema: acacia_render::material::MATERIAL_SHADER_SCHEMA,
            shader: AssetRef::new(AssetId::new()),
            abi_digest: [1; 32],
            interface_digest: [2; 32],
            descriptor_digest: [3; 32],
            uniform_size: 0,
            uniform_visibility: ShaderStages::empty(),
            properties: Vec::new(),
            samplers: Vec::new(),
            render: acacia_render::material::MaterialShaderRender::Passes { passes: Vec::new() },
        }),
        Arc::new(acacia_shader::engine::new_shader(VariantKey::new(
            "project://test",
            BTreeSet::new(),
        ))),
        Vec::new(),
    )
}

/// A material of a scalar `roughness` at byte 4, a color `tint` at byte 16
/// and one texture, its uniform words zero.
pub(crate) fn keyed_asset() -> AuthoredMaterialAsset {
    let texture = AssetRef::new(AssetId::new());
    let properties = vec![
        MaterialProperty::uniform("roughness", MaterialPropertyKind::Float, 4, Value::from_f32(0.25)),
        MaterialProperty::texture_binding(
            "surface_texture",
            texture.id(),
            MaterialTextureBinding {
                binding: 2,
                sampler_binding: 3,
                visibility: ShaderStages::FRAGMENT,
                color_space: TextureColorSpace::Srgb,
            },
        ),
        MaterialProperty::uniform("tint", MaterialPropertyKind::Color, 16, Value::from_f32(0.0)),
    ];
    AuthoredMaterialAsset::new(
        Arc::new(acacia_render::engine::material_instance_from_data(
            acacia_render::engine::MaterialInstanceData {
                surface: None,
                shader: AssetRef::new(AssetId::new()),
                shader_descriptor_digest: [3; 32],
                value_digest: [4; 32],
                uniform_words: vec![0; 8],
                textures: vec![MaterialInstanceTexture {
                    name: "surface_texture".to_string(),
                    binding: 2,
                    sampler_binding: 3,
                    color_space: TextureColorSpace::Srgb,
                    texture,
                }],
            },
        )),
        Arc::new(MaterialShader {
            schema: acacia_render::material::MATERIAL_SHADER_SCHEMA,
            shader: AssetRef::new(AssetId::new()),
            abi_digest: [1; 32],
            interface_digest: [2; 32],
            descriptor_digest: [3; 32],
            uniform_size: 32,
            uniform_visibility: ShaderStages::FRAGMENT,
            properties,
            samplers: Vec::new(),
            render: acacia_render::material::MaterialShaderRender::Passes { passes: Vec::new() },
        }),
        Arc::new(acacia_shader::engine::new_shader(VariantKey::new(
            "project://keyed-test",
            BTreeSet::new(),
        ))),
        vec![None],
    )
}

#[test]
fn store_updates_only_when_loaded_sources_change_and_retain_removes_stale_assets() {
    let id = MaterialId(AssetId::new());
    let first = asset();
    let identity = first.identity();
    assert_eq!(identity, first.clone().identity());
    let mut store = AuthoredMaterialStore::new();
    assert!(store.insert(id, first.clone()));
    assert!(!store.insert(id, first));

    let replacement = asset();
    assert_ne!(identity, replacement.identity());
    assert!(store.insert(id, replacement));
    assert!(store.contains(id));
    store.retain(|_| false);
    assert!(!store.contains(id));
}

#[test]
fn a_uniform_key_names_its_words_at_the_property_offset() {
    let asset = keyed_asset();
    assert_eq!(asset.uniform_range(material_property_key("roughness")), Some(1..2));
    assert_eq!(asset.uniform_range(material_property_key("tint")), Some(4..8));
    assert_eq!(asset.uniform_range(material_property_key("surface_texture")), None);
    assert_eq!(asset.uniform_range(material_property_key("missing")), None);
}

#[test]
fn a_texture_key_names_its_instance_texture() {
    let asset = keyed_asset();
    assert_eq!(asset.texture_index(material_property_key("surface_texture")), Some(0));
    assert_eq!(asset.texture_index(material_property_key("roughness")), None);
    assert_eq!(asset.texture_index(material_property_key("missing")), None);
}

#[test]
fn the_3d_renderer_draws_opaque_and_transparent_passes_and_skips_other_tags() {
    let pass = |name: &str, tag: MaterialPassTag| MaterialPass {
        name: name.to_owned(),
        depth_write: tag.default_depth_write(),
        tag,
        vertex_entry: "vs_main".to_owned(),
        fragment_entry: Some("fs_main".to_owned()),
        cull: MaterialCullMode::Back,
        front_face: acacia_core::FrontFace::default(),
        depth_compare: acacia_core::CompareFunction::LessEqual,
        blend: MaterialBlendMode::Opaque,
    };
    let mut asset = asset();
    Arc::make_mut(&mut asset.shader).render = MaterialShaderRender::Passes {
        passes: vec![
            pass("surface", MaterialPassTag::OPAQUE),
            pass("outline", MaterialPassTag::new("outline")),
            pass("caster", MaterialPassTag::SHADOW),
            pass("prepass", MaterialPassTag::DEPTH_ONLY),
            pass("glass", MaterialPassTag::TRANSPARENT),
        ],
    };

    let drawn = pipeline::surface_passes(&asset.shader)
        .map(|pass| pass.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(drawn, ["surface", "glass"]);
}

#[test]
fn surface_system_words_are_protected_from_runtime_property_overrides() {
    use acacia_render::material::MaterialSystemUniforms;
    use acacia_shader::MATERIAL_ALPHA_CUTOFF_FIELD;
    let mut asset = keyed_asset();
    let shader = Arc::make_mut(&mut asset.shader);
    shader.uniform_size = 32;
    shader.render = MaterialShaderRender::Unlit {
        system_uniforms: MaterialSystemUniforms {
            alpha_cutoff_offset: 8,
            double_sided_offset: 12,
        },
    };
    assert_eq!(asset.uniform_range(material_property_key("roughness")), Some(1..2));
    assert_eq!(
        asset.uniform_range(material_property_key(MATERIAL_ALPHA_CUTOFF_FIELD)),
        None
    );

    Arc::make_mut(&mut asset.shader).properties[0].offset = 8;
    assert_eq!(asset.uniform_range(material_property_key("roughness")), None);

    Arc::make_mut(&mut asset.shader).properties[0].offset = 4;
    Arc::make_mut(&mut asset.shader).properties[0].shader_name = Some(MATERIAL_ALPHA_CUTOFF_FIELD.into());
    assert_eq!(asset.uniform_range(material_property_key("roughness")), None);
}

use std::collections::BTreeSet;

use acacia_core::{AssetRef, TextureColorSpace};
use acacia_rhi::ShaderStages;
use acacia_shader::VariantKey;
use acacia_value::Value;

use super::*;
use acacia_render::material::{
    MaterialBlendMode, MaterialCullMode, MaterialInstanceTexture, MaterialPass, MaterialPassTag, MaterialProperty,
    MaterialPropertyKind, MaterialTextureBinding, material_property_key,
};

fn asset() -> AuthoredMaterialAsset {
    let shader_id = AssetId::new();
    AuthoredMaterialAsset::new(
        Arc::new(MaterialInstance {
            shader: AssetRef::new(shader_id),
            shader_descriptor_digest: [3; 32],
            value_digest: [4; 32],
            uniform_words: Vec::new(),
            textures: Vec::new(),
        }),
        Arc::new(MaterialShader {
            shader: AssetRef::new(AssetId::new()),
            abi_digest: [1; 32],
            interface_digest: [2; 32],
            descriptor_digest: [3; 32],
            uniform_size: 0,
            uniform_visibility: ShaderStages::empty(),
            properties: Vec::new(),
            samplers: Vec::new(),
            passes: Vec::new(),
        }),
        Arc::new(acacia_shader::engine::new_shader(VariantKey::new(
            "project://test",
            BTreeSet::new(),
        ))),
        Vec::new(),
    )
}

fn override_asset() -> (AuthoredMaterialAsset, AssetRef<Texture>, AssetRef<Texture>) {
    let shader_id = AssetId::new();
    let original_texture = AssetRef::new(AssetId::new());
    let replacement_texture = AssetRef::new(AssetId::new());
    let properties = vec![
        MaterialProperty::uniform("roughness", MaterialPropertyKind::Float, 0, Value::from_f32(0.25)),
        MaterialProperty::texture_binding(
            "surface_texture",
            original_texture.id(),
            MaterialTextureBinding {
                binding: 2,
                sampler_binding: 3,
                visibility: ShaderStages::FRAGMENT,
                color_space: TextureColorSpace::Srgb,
            },
        ),
    ];
    let asset = AuthoredMaterialAsset::new(
        Arc::new(MaterialInstance {
            shader: AssetRef::new(shader_id),
            shader_descriptor_digest: [3; 32],
            value_digest: [4; 32],
            uniform_words: vec![0.25f32.to_bits()],
            textures: vec![MaterialInstanceTexture {
                name: "surface_texture".to_string(),
                binding: 2,
                sampler_binding: 3,
                color_space: TextureColorSpace::Srgb,
                texture: original_texture,
            }],
        }),
        Arc::new(MaterialShader {
            shader: AssetRef::new(AssetId::new()),
            abi_digest: [1; 32],
            interface_digest: [2; 32],
            descriptor_digest: [3; 32],
            uniform_size: 4,
            uniform_visibility: ShaderStages::FRAGMENT,
            properties,
            samplers: Vec::new(),
            passes: Vec::new(),
        }),
        Arc::new(acacia_shader::engine::new_shader(VariantKey::new(
            "project://override-test",
            BTreeSet::new(),
        ))),
        vec![None],
    );
    (asset, original_texture, replacement_texture)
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
fn typed_overrides_apply_and_clear_back_to_baked_values() {
    let (mut asset, original_texture, replacement_texture) = override_asset();
    let material = MaterialId(AssetId::new());
    let signature = asset.binding_signature();
    let roughness = material_property_key("roughness");
    let surface_texture = material_property_key("surface_texture");
    let mut overrides = AuthoredMaterialOverrideStore::new();

    overrides
        .set_uniform(
            material,
            signature,
            roughness,
            MaterialPropertyKind::Float,
            &[0.75f32.to_bits()],
        )
        .unwrap();
    overrides
        .set_texture(material, signature, surface_texture, replacement_texture)
        .unwrap();

    assert!(asset.apply_overrides(overrides.get(material)).unwrap());
    assert_eq!(
        asset
            .uniform(signature, roughness, MaterialPropertyKind::Float)
            .unwrap(),
        &[0.75f32.to_bits()]
    );
    assert_eq!(asset.texture(signature, surface_texture).unwrap(), replacement_texture);
    assert!(!asset.apply_overrides(overrides.get(material)).unwrap());

    assert!(overrides.clear(material, signature).unwrap());
    assert!(asset.apply_overrides(overrides.get(material)).unwrap());
    assert_eq!(
        asset
            .uniform(signature, roughness, MaterialPropertyKind::Float)
            .unwrap(),
        &[0.25f32.to_bits()]
    );
    assert_eq!(asset.texture(signature, surface_texture).unwrap(), original_texture);
}

#[test]
fn capacity_reservations_are_invisible_and_clear_preserves_live_reservations() {
    let (mut asset, _, _) = override_asset();
    let id = MaterialId(AssetId::new());
    let key = material_property_key("roughness");
    let signature = asset.binding_signature();
    let mut overrides = AuthoredMaterialOverrideStore::new();
    let reservation = overrides.reserve_uniform_capacity(id, signature, 2);
    assert!(overrides.get(id).is_none());
    assert!(!asset.apply_overrides(overrides.get(id)).unwrap());
    assert!(overrides.reservation_is_current(id, &reservation));
    for _ in 0..3 {
        overrides
            .set_uniform(id, signature, key, MaterialPropertyKind::Float, &[0.5f32.to_bits()])
            .unwrap();
        assert!(asset.apply_overrides(overrides.get(id)).unwrap());
        assert!(overrides.clear(id, signature).unwrap());
        assert!(overrides.get(id).is_none());
        assert!(overrides.reservation_is_current(id, &reservation));
        assert!(asset.apply_overrides(overrides.get(id)).unwrap());
    }
    drop(reservation);
    let next = overrides.reserve_uniform_capacity(id, signature, 2);
    assert!(overrides.reservation_is_current(id, &next));
}

#[test]
fn clearing_one_override_restores_that_property_and_preserves_other_overrides() {
    let (mut asset, _, texture) = override_asset();
    let id = MaterialId(AssetId::new());
    let signature = asset.binding_signature();
    let key = material_property_key("roughness");
    let texture_key = material_property_key("surface_texture");
    let mut overrides = AuthoredMaterialOverrideStore::new();
    let reservation = overrides.reserve_uniform_capacity(id, signature, 2);
    overrides
        .set_uniform(id, signature, key, MaterialPropertyKind::Float, &[0.75f32.to_bits()])
        .unwrap();
    overrides.set_texture(id, signature, texture_key, texture).unwrap();
    asset.apply_overrides(overrides.get(id)).unwrap();
    assert!(overrides.clear_property(id, signature, key).unwrap());
    assert!(!overrides.clear_property(id, signature, key).unwrap());
    assert!(asset.apply_overrides(overrides.get(id)).unwrap());
    assert_eq!(
        asset.uniform(signature, key, MaterialPropertyKind::Float).unwrap(),
        &[0.25f32.to_bits()]
    );
    assert_eq!(asset.texture(signature, texture_key).unwrap(), texture);
    assert!(overrides.reservation_is_current(id, &reservation));
    assert!(overrides.clear_property(id, signature + 1, texture_key).is_err());
}

#[test]
fn override_validation_rejects_wrong_kind_and_short_baked_payload() {
    let (mut asset, _, _) = override_asset();
    let material = MaterialId(AssetId::new());
    let signature = asset.binding_signature();
    let roughness = material_property_key("roughness");
    let mut overrides = AuthoredMaterialOverrideStore::new();

    overrides
        .set_uniform(material, signature, roughness, MaterialPropertyKind::Vec2, &[0, 0])
        .unwrap();
    assert!(matches!(
        asset.apply_overrides(overrides.get(material)),
        Err(AuthoredMaterialError::OverrideKindMismatch { .. })
    ));

    let (mut asset, _, _) = override_asset();
    Arc::make_mut(&mut asset.instance).uniform_words.clear();
    asset.uniform_words.clear();
    let mut overrides = AuthoredMaterialOverrideStore::new();
    overrides
        .set_uniform(
            material,
            signature,
            roughness,
            MaterialPropertyKind::Float,
            &[0.5f32.to_bits()],
        )
        .unwrap();
    assert_eq!(
        asset.apply_overrides(overrides.get(material)),
        Err(AuthoredMaterialError::ShortUniformPayload)
    );
}

#[test]
fn pending_override_replaces_a_stale_shader_schema() {
    let material = MaterialId(AssetId::new());
    let property = material_property_key("roughness");
    let mut overrides = AuthoredMaterialOverrideStore::new();

    overrides
        .set_uniform(material, 1, property, MaterialPropertyKind::Float, &[0.25f32.to_bits()])
        .unwrap();
    overrides
        .set_uniform(material, 2, property, MaterialPropertyKind::Float, &[0.75f32.to_bits()])
        .unwrap();

    let current = overrides.get(material).unwrap();
    assert_eq!(current.binding_signature(), 2);
    assert_eq!(
        current.value(property, MaterialPropertyKind::Float),
        Some(&Value::from_f32(0.75))
    );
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
    Arc::make_mut(&mut asset.shader).passes = vec![
        pass("surface", MaterialPassTag::OPAQUE),
        pass("outline", MaterialPassTag::new("outline")),
        pass("caster", MaterialPassTag::SHADOW),
        pass("prepass", MaterialPassTag::DEPTH_ONLY),
        pass("glass", MaterialPassTag::TRANSPARENT),
    ];

    let drawn = pipeline::surface_passes(&asset.shader)
        .map(|pass| pass.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(drawn, ["surface", "glass"]);
}

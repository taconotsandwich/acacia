use acacia_core::{AssetId, AssetRef, Color};
use acacia_ecs::World;
use acacia_material::{
    AuthoredMaterialAsset, AuthoredMaterialOverrideStore, AuthoredMaterialStore, MaterialStore, PbrMaterial,
};
use acacia_render::material::{MaterialInstance, MaterialProperty, MaterialPropertyKind, MaterialShader};
use acacia_render3d::MaterialId;
use acacia_shader::VariantKey;
use acacia_value::Value;
use std::{collections::BTreeSet, sync::Arc};

pub fn authored() -> AuthoredMaterialAsset {
    let properties = vec![
        MaterialProperty::uniform("roughness", MaterialPropertyKind::Float, 0, Value::from_f32(0.25)),
        MaterialProperty::uniform("tint", MaterialPropertyKind::Color, 4, Value::Color(Color::WHITE)),
        MaterialProperty::uniform("other", MaterialPropertyKind::Float, 20, Value::from_f32(0.75)),
        MaterialProperty::uniform("glow", MaterialPropertyKind::Vec3, 24, Value::Vec3(Default::default())),
    ];
    AuthoredMaterialAsset::new(
        Arc::new(MaterialInstance {
            shader: AssetRef::new(AssetId::new()),
            shader_descriptor_digest: [3; 32],
            value_digest: [4; 32],
            uniform_words: [0.25f32, 1., 1., 1., 1., 0.75, 0., 0., 0.].map(f32::to_bits).to_vec(),
            textures: Vec::new(),
        }),
        Arc::new(MaterialShader {
            shader: AssetRef::new(AssetId::new()),
            abi_digest: [1; 32],
            interface_digest: [2; 32],
            descriptor_digest: [3; 32],
            uniform_size: 36,
            uniform_visibility: serde_json::from_str("\"FRAGMENT\"").unwrap(),
            properties,
            samplers: Vec::new(),
            passes: Vec::new(),
        }),
        Arc::new(acacia_shader::engine::new_shader(VariantKey::new(
            "project://tween-material",
            BTreeSet::new(),
        ))),
        Vec::new(),
    )
}

pub fn install(world: &mut World) -> (MaterialId, MaterialId) {
    let builtin = MaterialId(AssetId::new());
    let authored_id = MaterialId(AssetId::from_stable_name("test://tween-material"));
    let mut materials = MaterialStore::new();
    materials.insert(builtin, PbrMaterial::default());
    world.insert_resource(materials);
    let mut authored_materials = AuthoredMaterialStore::new();
    authored_materials.insert(authored_id, authored());
    world.insert_resource(authored_materials);
    world.insert_resource(AuthoredMaterialOverrideStore::new());
    (builtin, authored_id)
}

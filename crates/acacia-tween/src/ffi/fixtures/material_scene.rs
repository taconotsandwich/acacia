use acacia_core::{AssetId, AssetRef};
use acacia_ecs::World;
use acacia_material::{
    AuthoredMaterialAsset, AuthoredMaterialOverrideStore, AuthoredMaterialStore, MaterialInstance,
    MaterialProperty, MaterialShader, MaterialStore, PbrMaterial,
};
use acacia_render3d::MaterialId;
use acacia_shader::{Shader, VariantKey};
use std::{collections::BTreeSet, sync::Arc};

pub fn authored() -> AuthoredMaterialAsset {
    let properties = vec![
        MaterialProperty::Float {
            name: "roughness".into(),
            offset: 0,
            default: 0.25,
        },
        MaterialProperty::Color {
            name: "tint".into(),
            offset: 4,
            default: [1.; 4],
        },
        MaterialProperty::Float {
            name: "other".into(),
            offset: 20,
            default: 0.75,
        },
        MaterialProperty::Vec3 {
            name: "glow".into(),
            offset: 24,
            default: [0.; 3],
        },
    ];
    AuthoredMaterialAsset::new(
        Arc::new(MaterialInstance {
            shader: AssetRef::new(AssetId::new()),
            shader_descriptor_digest: [3; 32],
            value_digest: [4; 32],
            uniform_words: [0.25f32, 1., 1., 1., 1., 0.75, 0., 0., 0.]
                .map(f32::to_bits)
                .to_vec(),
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
        Arc::new(Shader::new(VariantKey::new(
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

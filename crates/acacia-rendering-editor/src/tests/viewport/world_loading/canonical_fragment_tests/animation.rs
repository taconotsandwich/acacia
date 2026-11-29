use acacia_core::AssetId;

use super::canonical_component_entry;

pub fn canonical_animation_controller_components(
    skeleton_id: AssetId,
    graph_id: AssetId,
    bone_count: u16,
) -> acacia_binary::Table {
    let mut components = acacia_binary::Table::new();
    for (key, payload) in [
        canonical_component_entry(
            "acacia.animation.SkeletonRef",
            &[(
                "Skeleton",
                acacia_binary::Value::String(skeleton_id.to_string()),
            )],
        ),
        canonical_component_entry(
            "acacia.animation.Animator3D",
            &[
                ("Graph", acacia_binary::Value::String(graph_id.to_string())),
                ("Speed", acacia_binary::Value::Float(1.0)),
                ("LodLevel", acacia_binary::Value::Integer(0)),
            ],
        ),
        canonical_component_entry(
            "acacia.animation.PoseOutput",
            &[(
                "BoneCount",
                acacia_binary::Value::Integer(bone_count as i64),
            )],
        ),
        canonical_component_entry(
            "acacia.animation.SkinningData",
            &[(
                "BoneCount",
                acacia_binary::Value::Integer(bone_count as i64),
            )],
        ),
        canonical_component_entry("acacia.animation.MorphWeights", &[]),
    ] {
        components.insert(key, payload);
    }
    components
}

pub fn canonical_animation_mesh_components(
    skin_id: AssetId,
    morph_id: AssetId,
    bone_count: u16,
) -> acacia_binary::Table {
    let mut components = acacia_binary::Table::new();
    for (key, payload) in [
        canonical_component_entry(
            "acacia.animation.SkinRef",
            &[("Skin", acacia_binary::Value::String(skin_id.to_string()))],
        ),
        canonical_component_entry(
            "acacia.animation.MorphTargetRef",
            &[("Morphs", acacia_binary::Value::String(morph_id.to_string()))],
        ),
        canonical_component_entry(
            "acacia.animation.SkinningData",
            &[(
                "BoneCount",
                acacia_binary::Value::Integer(bone_count as i64),
            )],
        ),
    ] {
        components.insert(key, payload);
    }
    components
}

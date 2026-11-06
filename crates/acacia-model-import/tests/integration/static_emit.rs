use acacia_api_desc::DescriptorKey;
#[path = "lightmap_uv.rs"]
mod lightmap_uv;
use acacia_core::AssetId;
use acacia_model_import::{
    ModelAnimation, ModelDocument, ModelImportSettings, ModelInfluence, ModelMesh, ModelMorph,
    ModelNode, ModelSkeleton, ModelSkin, ModelTransform, NodeAttachment, PassthroughEncoder,
    emit_model,
};

#[path = "support/mod.rs"]
mod support;

#[test]
fn mesh_only_emission_omits_animation_owned_assets_and_components() {
    let mesh = ModelMesh {
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        indices: vec![0, 1, 2],
        skin: Some(0),
        morph_targets: vec![0],
        ..ModelMesh::default()
    };
    let document = ModelDocument {
        nodes: vec![ModelNode {
            stable_key: "mesh".to_string(),
            name: "Mesh".to_string(),
            parent: None,
            transform: ModelTransform::default(),
            attachment: NodeAttachment::Mesh { mesh: 0 },
        }],
        meshes: vec![mesh],
        skeleton: Some(ModelSkeleton {
            bone_names: vec!["Root".to_string()],
            parent_indices: vec![-1],
            rest_pose: Vec::new(),
            inverse_bind_matrices: Vec::new(),
            model_node_indices: vec![Some(0)],
            model_node_import_scales: vec![1.0],
        }),
        skins: vec![ModelSkin {
            influences: vec![ModelInfluence {
                joints: vec![0],
                weights: vec![1.0],
            }],
            ..Default::default()
        }],
        morphs: vec![ModelMorph {
            name: "Shape".to_string(),
            default_weight: 0.0,
            position_deltas: vec![[0.0, 0.0, 0.1]; 3],
            normal_deltas: Vec::new(),
        }],
        animations: vec![ModelAnimation {
            name: "Idle".to_string(),
            duration: 1.0,
            sample_rate: 30.0,
            looping: true,
            bone_tracks: Vec::new(),
            morph_tracks: Vec::new(),
        }],
        ..ModelDocument::default()
    };

    let cache = tempfile::tempdir().expect("create cache");
    let asset_root = cache.path().join("assets");
    std::fs::create_dir(&asset_root).expect("create asset root");
    let source_path = asset_root.join("model.gltf");
    std::fs::write(&source_path, b"static model fixture").expect("write model source");
    let asset_id = AssetId::new();
    let source_key = acacia_asset::AssetKey::project("assets/model.gltf").unwrap();
    let context = support::execute_request(
        asset_id,
        source_key,
        source_path.to_str().expect("source path is UTF-8"),
        asset_root.to_str().expect("asset root is UTF-8"),
        acacia_asset::ImporterSettings::empty(),
        acacia_asset::ImportTarget::default(),
        cache.path(),
    );
    let result = emit_model(
        &context,
        &document,
        &ModelImportSettings::default(),
        &PassthroughEncoder,
    )
    .expect("emit static model");

    for type_name in [
        "acacia.animation3d.skeleton",
        "acacia.animation3d.animationclip3d",
        "acacia.animation3d.animationgraph",
        "acacia.animation3d.skin",
        "acacia.animation3d.morphtargetdata",
    ] {
        assert!(
            !result
                .outputs
                .iter()
                .any(|output| output.type_name == type_name)
        );
    }

    let node = result
        .outputs
        .iter()
        .find(|output| output.type_name == "acacia.node.nodeasset")
        .expect("generated node");
    let bytes = std::fs::read(&node.output_path).expect("read node");
    let file = acacia_node::binary::read_binary(&bytes).expect("decode packed node");
    for key in [
        "acacia.animation.SkeletonRef",
        "acacia.animation.SkinRef",
        "acacia.animation.MorphTargetRef",
        "acacia.animation.TransformAnimationTarget3D",
    ] {
        let component = DescriptorKey::new(key)
            .expect("valid descriptor key")
            .descriptor_id()
            .to_string();
        assert!(
            file.nodes
                .iter()
                .all(|node| !node.components.contains_key(&component))
        );
    }
}

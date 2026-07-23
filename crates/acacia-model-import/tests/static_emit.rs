#![cfg(all(feature = "mesh", not(feature = "animation")))]

use acacia_api_desc::DescriptorKey;
use acacia_asset::{ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest};
use acacia_core::AssetId;
use acacia_model_import::{
    emit_model, ModelAnimation, ModelDocument, ModelImportSettings, ModelInfluence, ModelMesh,
    ModelMorph, ModelNode, ModelSkeleton, ModelSkin, ModelTransform, NodeAttachment,
    PassthroughEncoder,
};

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
        }],
        morphs: vec![ModelMorph {
            name: "Shape".to_string(),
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
    let asset_id = AssetId::new();
    let source_key = acacia_asset::AssetKey::project("assets/model.gltf").unwrap();
    let analyze_request = ImportAnalyzeRequest::new(
        asset_id,
        source_key.clone(),
        "model.gltf",
        ".",
        acacia_asset::ImporterSettings::empty(),
        acacia_asset::ImportTarget::default(),
        [(source_key, asset_id)].into_iter().collect(),
    )
    .unwrap();
    let analysis = ImportAnalysis::new("test").unwrap();
    let context = ImportExecuteRequest::from_analysis(
        &analyze_request,
        &analysis,
        cache.path().to_string_lossy(),
    )
    .unwrap();
    let result = emit_model(
        &context,
        &document,
        &ModelImportSettings::default(),
        &PassthroughEncoder,
    )
    .expect("emit static model");

    for type_name in [
        "Skeleton",
        "AnimationClip3D",
        "AnimationGraph",
        "Skin",
        "MorphTargetData",
    ] {
        assert!(!result
            .outputs
            .iter()
            .any(|output| output.type_name == type_name));
    }

    let node = result
        .outputs
        .iter()
        .find(|output| output.type_name == "Node")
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
        assert!(file
            .nodes
            .iter()
            .all(|node| !node.components.contains_key(&component)));
    }
}

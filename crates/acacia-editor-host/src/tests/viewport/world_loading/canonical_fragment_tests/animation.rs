use acacia_animation3d::clip::AnimationClip3D;
use acacia_animation3d::components::{Animator3D, PoseOutput, SkeletonRef, SkinRef};
use acacia_animation3d::graph::descriptor::encode_clip_graph_descriptor;
use acacia_animation3d::morph::{MorphTarget, MorphTargetData, MorphTargetRef};
use acacia_animation3d::skeleton::{BoneTransform, Skeleton};
use acacia_animation3d::skinning::{Skin, SkinInfluence};
use acacia_asset::ImportTarget;
use acacia_core::AssetId;
use acacia_node::{remap_descendant_id, NodeFile, NodeHeader, NodeSettings};
use glam::Mat4;
use uuid::Uuid;

use super::{
    canonical_component_entry, node_3d, write_fragment_manifest, write_manifest_output,
    ViewportRenderer,
};

fn canonical_animation_controller_components(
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
                ("Enabled", acacia_binary::Value::Boolean(true)),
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

fn canonical_animation_mesh_components(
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

#[test]
fn canonical_fragment_hydrates_and_refreshes_animation_subassets() {
    const FRAGMENT_ROOT_SOURCE_ID: u128 = 0x910;
    const CONTROLLER_SOURCE_ID: u128 = 0x901;
    const MESH_SOURCE_ID: u128 = 0x902;

    let project = tempfile::tempdir().unwrap();

    let skeleton_id = AssetId::new();
    let skin_id = AssetId::new();
    let morph_id = AssetId::new();
    let clip_id = AssetId::new();
    let graph_id = AssetId::new();
    let skeleton = Skeleton::new(
        vec!["root".to_string()],
        vec![-1],
        vec![BoneTransform::IDENTITY],
        vec![Mat4::IDENTITY],
    );
    let clip = AnimationClip3D::new(skeleton_id, 1.0, 30.0);
    let skin = Skin {
        skeleton_id,
        influences: vec![SkinInfluence::default()],
        bind_correction: Vec::new(),
        node_bind_inverse: Mat4::IDENTITY,
    };
    let morph = MorphTargetData {
        vertex_count: 1,
        targets: vec![MorphTarget {
            name: "Smile".to_string(),
            default_weight: 0.0,
            position_deltas: vec![[0.0, 0.0, 0.0]],
            normal_deltas: vec![[0.0, 0.0, 0.0]],
        }],
    };
    for (id, bytes, type_name) in [
        (
            skeleton_id,
            acacia_animation3d::asset_codec::encode(&skeleton).unwrap(),
            "acacia.animation3d.skeleton",
        ),
        (
            skin_id,
            acacia_animation3d::asset_codec::encode(&skin).unwrap(),
            "acacia.animation3d.skin",
        ),
        (
            morph_id,
            acacia_animation3d::asset_codec::encode(&morph).unwrap(),
            "acacia.animation3d.morphtargetdata",
        ),
        (
            clip_id,
            acacia_animation3d::asset_codec::encode(&clip).unwrap(),
            "acacia.animation3d.animationclip3d",
        ),
        (
            graph_id,
            encode_clip_graph_descriptor(skeleton_id, clip_id),
            "acacia.animation3d.animationgraph",
        ),
    ] {
        write_manifest_output(
            project.path(),
            &format!("assets/{id}.source"),
            id,
            id,
            None,
            type_name,
            &bytes,
        );
    }

    let fragment = NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(0x900),
            name: "animated".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        },
        nodes: vec![
            node_3d(
                FRAGMENT_ROOT_SOURCE_ID,
                "animated",
                None,
                acacia_binary::Table::new(),
            ),
            node_3d(
                CONTROLLER_SOURCE_ID,
                "Controller",
                Some(FRAGMENT_ROOT_SOURCE_ID),
                canonical_animation_controller_components(skeleton_id, graph_id, 1),
            ),
            node_3d(
                MESH_SOURCE_ID,
                "Mesh",
                Some(CONTROLLER_SOURCE_ID),
                canonical_animation_mesh_components(skin_id, morph_id, 1),
            ),
        ],
    };
    let source_asset_id = AssetId::new();
    let fragment_asset_id = AssetId::subasset(source_asset_id, "node.acacia");
    let fragment_bytes = acacia_node::binary::write_binary(&fragment).unwrap();
    let fragment_path = "assets/animated.glb#node.acacia";
    write_fragment_manifest(
        project.path(),
        "assets/animated.glb",
        source_asset_id,
        fragment_asset_id,
        &fragment_bytes,
    );
    let mut write = acacia_asset::ProjectImportStore::begin_write(project.path()).unwrap();
    *write.registry_mut() = acacia_asset::AssetRegistry::from_toml(&format!(
            "schema = 2\n\n[[assets]]\nid = \"{source_asset_id}\"\npath = \"assets/animated.glb\"\nkey = \"project://assets/animated.glb\"\ntype_name = \"acacia.asset.model\"\n\n[assets.importer]\nimporter_id = \"gltf\"\n\n[assets.importer.settings]\n\n[[assets]]\nid = \"{fragment_asset_id}\"\npath = \"{fragment_path}\"\nkey = \"project://{fragment_path}\"\ntype_name = \"acacia.node.nodeasset\"\n"
        ))
        .unwrap();
    write.commit().unwrap();

    let instance_root = Uuid::from_u128(0xF10);
    let mut instance = node_3d(0xF10, "animated", Some(0x1), acacia_binary::Table::new());
    instance.instance = Some(fragment_path.into());
    let world = NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(0xAAB),
            name: "main".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        },
        nodes: vec![
            node_3d(0x1, "Root", None, acacia_binary::Table::new()),
            instance,
        ],
    };

    let mut renderer = ViewportRenderer::new(64, 64);
    renderer.set_project_root(project.path().to_path_buf());
    renderer
        .set_project_import_store(project.path().to_path_buf(), ImportTarget::default())
        .unwrap();
    renderer.reload_world(&world).unwrap();

    let entity_for = |renderer: &ViewportRenderer, source_id: u128| {
        let node_id = remap_descendant_id(instance_root, Uuid::from_u128(source_id)).to_string();
        renderer
            .entity_to_node
            .iter()
            .find_map(|(entity, mapped)| (mapped == &node_id).then_some(*entity))
            .unwrap()
    };
    let controller = entity_for(&renderer, CONTROLLER_SOURCE_ID);
    let mesh = entity_for(&renderer, MESH_SOURCE_ID);
    assert_eq!(
        renderer
            .app
            .world
            .get_component::<SkeletonRef>(controller)
            .unwrap()
            .skeleton
            .get()
            .unwrap()
            .bone_count,
        1
    );
    assert!(renderer
        .app
        .world
        .get_component::<Animator3D>(controller)
        .unwrap()
        .graph_instance
        .graph
        .get()
        .is_some());
    assert!(renderer
        .app
        .world
        .get_component::<SkinRef>(mesh)
        .unwrap()
        .skin
        .get()
        .is_some());
    assert!(renderer
        .app
        .world
        .get_component::<MorphTargetRef>(mesh)
        .unwrap()
        .morphs
        .get()
        .is_some());

    let replacement = Skeleton::new(
        vec!["root".to_string(), "child".to_string()],
        vec![-1, 0],
        vec![BoneTransform::IDENTITY; 2],
        vec![Mat4::IDENTITY; 2],
    );
    let replacement_clip = AnimationClip3D::new(skeleton_id, 2.0, 30.0);
    write_manifest_output(
        project.path(),
        &format!("assets/{skeleton_id}.source"),
        skeleton_id,
        skeleton_id,
        None,
        "acacia.animation3d.skeleton",
        &acacia_animation3d::asset_codec::encode(&replacement).unwrap(),
    );
    write_manifest_output(
        project.path(),
        &format!("assets/{clip_id}.source"),
        clip_id,
        clip_id,
        None,
        "acacia.animation3d.animationclip3d",
        &acacia_animation3d::asset_codec::encode(&replacement_clip).unwrap(),
    );
    renderer
        .refresh_imported_assets(&[skeleton_id, clip_id], &[])
        .unwrap();

    assert_eq!(
        renderer
            .app
            .world
            .get_component::<PoseOutput>(controller)
            .unwrap()
            .local_transforms
            .len(),
        2
    );
    assert_eq!(
        renderer
            .app
            .world
            .get_resource::<acacia_loader::AssetServer>()
            .unwrap()
            .get_handle::<AnimationClip3D>(clip_id)
            .unwrap()
            .get()
            .unwrap()
            .duration,
        2.0
    );
}

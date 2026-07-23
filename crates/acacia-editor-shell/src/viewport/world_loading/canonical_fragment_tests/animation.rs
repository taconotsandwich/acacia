use acacia_animation::clip::AnimationClip3D;
use acacia_animation::components::{Animator3D, PoseOutput, SkeletonRef, SkinRef};
use acacia_animation::graph::descriptor::encode_clip_graph_descriptor;
use acacia_animation::morph::{MorphTarget, MorphTargetData, MorphTargetRef};
use acacia_animation::skeleton::{BoneTransform, Skeleton};
use acacia_animation::skinning::{Skin, SkinInfluence};
use acacia_asset::{project_import_cache_dir, target_cache_dir, target_cache_path, ImportTarget};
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
    let cache_root = project_import_cache_dir(project.path());
    let cache_dir = target_cache_dir(&cache_root, &ImportTarget::default());
    std::fs::create_dir_all(&cache_dir).unwrap();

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
    };
    let morph = MorphTargetData {
        vertex_count: 1,
        targets: vec![MorphTarget {
            name: "Smile".to_string(),
            position_deltas: vec![[0.0, 0.0, 0.0]],
            normal_deltas: vec![[0.0, 0.0, 0.0]],
        }],
    };
    for (id, bytes, type_name) in [
        (
            skeleton_id,
            bincode::serialize(&skeleton).unwrap(),
            "Skeleton",
        ),
        (skin_id, bincode::serialize(&skin).unwrap(), "Skin"),
        (
            morph_id,
            bincode::serialize(&morph).unwrap(),
            "MorphTargetData",
        ),
        (
            clip_id,
            bincode::serialize(&clip).unwrap(),
            "AnimationClip3D",
        ),
        (
            graph_id,
            encode_clip_graph_descriptor(skeleton_id, clip_id),
            "AnimationGraph",
        ),
    ] {
        let output_path = cache_dir.join(format!("{id}.animationdata"));
        std::fs::write(&output_path, bytes).unwrap();
        write_manifest_output(
            &cache_root,
            &format!("assets/{id}.source"),
            id,
            None,
            type_name,
            &output_path,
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
    let fragment_output =
        target_cache_path(&cache_root, &ImportTarget::default(), fragment_asset_id);
    std::fs::write(
        &fragment_output,
        acacia_node::binary::write_binary(&fragment).unwrap(),
    )
    .unwrap();
    let fragment_path = "assets/animated.glb#node.acacia";
    write_fragment_manifest(
        &cache_root,
        "assets/animated.glb",
        fragment_asset_id,
        &fragment_output,
    );
    std::fs::write(
        project.path().join("assets.registry"),
        format!(
            "schema = 2\n\n[[assets]]\nid = \"{source_asset_id}\"\npath = \"assets/animated.glb\"\nkey = \"project://assets/animated.glb\"\ntype_name = \"Model\"\n\n[assets.importer]\nimporter_id = \"gltf\"\n\n[assets.importer.settings]\n\n[[assets]]\nid = \"{fragment_asset_id}\"\npath = \"{fragment_path}\"\nkey = \"project://{fragment_path}\"\ntype_name = \"Node\"\n"
        ),
    )
    .unwrap();

    let instance_root = Uuid::from_u128(0xF10);
    let mut instance = node_3d(0xF10, "animated", Some(0x1), acacia_binary::Table::new());
    instance.instance = Some(fragment_path.to_string());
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
    renderer.set_import_cache(cache_root.clone(), ImportTarget::default());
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
    let skeleton_path = cache_dir.join(format!("{skeleton_id}.animationdata"));
    let clip_path = cache_dir.join(format!("{clip_id}.animationdata"));
    std::fs::write(&skeleton_path, bincode::serialize(&replacement).unwrap()).unwrap();
    std::fs::write(&clip_path, bincode::serialize(&replacement_clip).unwrap()).unwrap();
    write_manifest_output(
        &cache_root,
        &format!("assets/{skeleton_id}.source"),
        skeleton_id,
        None,
        "Skeleton",
        &skeleton_path,
    );
    write_manifest_output(
        &cache_root,
        &format!("assets/{clip_id}.source"),
        clip_id,
        None,
        "AnimationClip3D",
        &clip_path,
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

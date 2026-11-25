//! A project with one animator and one sprite, whose assets are imported the way a
//! model importer publishes a primary output with its subassets.

use std::path::Path;

use acacia_animation2d::{PlaybackDirection, SpriteAnimationClip, StoredSpriteAnimationClip};
use acacia_animation3d::clip::{AnimationClip3D, LoopMode};
use acacia_animation3d::graph::descriptor::{
    AnimationGraphDescriptor, AnimationNodeDescriptor, AnimationNodeId, AnimationParameterDefault,
    AnimationParameterDescriptor, AnimationParameterId, AnimationStateDescriptor,
    compile_descriptor, encode_animation_graph_descriptor,
};
use acacia_animation3d::graph::node::AnimationGraph;
use acacia_animation3d::skeleton::{BoneTransform, Skeleton};
use acacia_api_desc::{DescriptorKey, FieldId};
use acacia_asset::{
    AssetKey, AssetRegistry, ImportActionIdentity, ImportPrimaryInput, ImportRecord, ImportTarget,
    ImporterActionIdentity, ImporterImplementation, ImporterSettings, ManifestOutput,
    ProjectImportStore, hash_bytes,
};
use acacia_binary::{Table, Value};
use acacia_core::{Asset, AssetId};
use acacia_editor_play::backend_contract::{minimal_node, minimal_world};
use acacia_node::file::{NodeData, NodeFile};
use glam::Mat4;
use uuid::Uuid;

const SOURCE: &str = "assets/animated.fixture";
pub(super) const IDLE_NODE: u32 = 1;
pub(super) const JUMP_NODE: u32 = 2;
pub(super) const CHANNEL: u32 = 3;

pub(super) struct Project {
    pub(super) dir: tempfile::TempDir,
    pub(super) world: NodeFile,
    pub(super) graph: AssetId,
    pub(super) revision: u64,
    pub(super) idle: AssetId,
    pub(super) jump: AssetId,
    pub(super) sprite_clip: AssetId,
    pub(super) walker: Uuid,
    pub(super) sprite: Uuid,
}

fn clip_bytes(skeleton: AssetId, duration: f32, mode: LoopMode) -> Vec<u8> {
    let mut clip = AnimationClip3D::new(skeleton, duration, 30.0);
    clip.loop_mode = mode;
    acacia_animation3d::asset_codec::encode(&clip).unwrap()
}

fn descriptor(skeleton: AssetId, idle: AssetId, jump: AssetId) -> AnimationGraphDescriptor {
    let clip = |id, clip: AssetId| AnimationNodeDescriptor::Clip {
        id: AnimationNodeId(id),
        clip: clip.into(),
        speed_parameter: None,
    };
    let state = |name: &str, pose| AnimationStateDescriptor {
        name: name.into(),
        pose: AnimationNodeId(pose),
        tags: Vec::new(),
    };
    AnimationGraphDescriptor {
        skeleton_id: skeleton,
        parameters: vec![AnimationParameterDescriptor {
            id: AnimationParameterId(1),
            name: "mix".into(),
            default_value: AnimationParameterDefault::Float(0.25),
        }],
        slots: Vec::new(),
        nodes: vec![
            clip(IDLE_NODE, idle),
            clip(JUMP_NODE, jump),
            AnimationNodeDescriptor::PlaybackChannel {
                id: AnimationNodeId(CHANNEL),
                states: vec![state("Idle", IDLE_NODE), state("Jump", JUMP_NODE)],
            },
        ],
        output: AnimationNodeId(CHANNEL),
        source_nodes: Vec::new(),
    }
}

/// One source imported into every asset the world needs, the way a model importer
/// publishes a primary output with its subassets.
fn publish(root: &Path, source: AssetId, outputs: &[(AssetId, Option<&str>, &str, Vec<u8>)]) {
    let target = ImportTarget::editor();
    let mut registry = String::from("schema = 1\n");
    for (asset, subasset, type_name, _) in outputs {
        let path = match subasset {
            Some(subasset) => format!("{SOURCE}#{subasset}"),
            None => SOURCE.to_owned(),
        };
        registry.push_str(&format!(
            "\n[[assets]]\nid = \"{asset}\"\npath = \"{path}\"\nkey = \"project://{path}\"\ntype_name = \"{type_name}\"\n"
        ));
        if subasset.is_none() {
            registry.push_str(
                "\n[assets.importer]\nimporter_id = \"test-fixture\"\n\n[assets.importer.settings]\n",
            );
        }
    }
    let mut write = ProjectImportStore::begin_write(root).unwrap();
    *write.registry_mut() = AssetRegistry::from_toml(&registry).unwrap();
    let savepoint = write.begin_savepoint().unwrap();
    let staged: Vec<_> = outputs
        .iter()
        .map(|(asset, _, _, bytes)| {
            let path = savepoint.output_dir().join(format!("{asset}.bin"));
            std::fs::write(&path, bytes).unwrap();
            path
        })
        .collect();
    let prepared = savepoint.prepare(&staged).unwrap();
    let objects: Vec<_> = prepared
        .outputs()
        .map(|output| output.object_sha256().clone())
        .collect();
    write
        .manifest_mut(&target)
        .upsert(ImportRecord {
            action: ImportActionIdentity::new(
                ImportPrimaryInput::new(
                    source,
                    AssetKey::project(SOURCE).unwrap(),
                    hash_bytes(b"fixture source"),
                )
                .unwrap(),
                Vec::new(),
                Vec::new(),
                ImporterSettings::empty(),
                target.clone(),
                ImporterActionIdentity::new(
                    "test-fixture",
                    "1",
                    "1",
                    "acacia-play-child-tests",
                    "acacia-test-engine",
                    ImporterImplementation::BuiltIn,
                )
                .unwrap(),
            )
            .unwrap(),
            outputs: outputs
                .iter()
                .zip(objects)
                .map(
                    |((asset, subasset, type_name, _), object_sha256)| ManifestOutput {
                        asset_id: *asset,
                        subasset: subasset.map(str::to_owned),
                        type_name: (*type_name).to_owned(),
                        object_sha256,
                        dependencies: Vec::new(),
                    },
                )
                .collect(),
        })
        .unwrap();
    write.publish_savepoint(prepared).unwrap();
    write.commit().unwrap();
}

fn component(key: &str, fields: &[(&str, Value)]) -> (String, Value) {
    let key = DescriptorKey::new(key).unwrap();
    let mut encoded = Table::new();
    for (field, value) in fields {
        encoded.insert(
            FieldId::from_component_field(&key, field).to_string(),
            value.clone(),
        );
    }
    let mut payload = Table::new();
    payload.insert(
        acacia_node::file::COMPONENT_FIELDS_FIELD.to_string(),
        Value::Table(encoded),
    );
    (key.descriptor_id().to_string(), Value::Table(payload))
}

pub(super) fn project() -> Project {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("acacia.toml"),
        "[project]\nname = \"animated\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = [\"acacia-animation3d\", \"acacia-animation2d\"]\n",
    )
    .unwrap();

    let graph = AssetId::new();
    let skeleton = AssetId::subasset(graph, "skeleton");
    let idle = AssetId::subasset(graph, "idle");
    let jump = AssetId::subasset(graph, "jump");
    let sprite_clip = AssetId::subasset(graph, "sprite");
    let authored = descriptor(skeleton, idle, jump);
    let stored_sprite_clip = StoredSpriteAnimationClip {
        frames: Vec::new(),
        frame_durations: Vec::new(),
        repeat_count: 0,
        direction: PlaybackDirection::Forward,
    };
    publish(
        dir.path(),
        graph,
        &[
            (
                graph,
                None,
                AnimationGraph::TYPE_NAME,
                encode_animation_graph_descriptor(&authored),
            ),
            (
                skeleton,
                Some("skeleton"),
                Skeleton::TYPE_NAME,
                acacia_animation3d::asset_codec::encode(&Skeleton::new(
                    vec!["root".into()],
                    vec![-1],
                    vec![BoneTransform::IDENTITY],
                    vec![Mat4::IDENTITY],
                ))
                .unwrap(),
            ),
            (
                idle,
                Some("idle"),
                AnimationClip3D::TYPE_NAME,
                clip_bytes(skeleton, 60.0, LoopMode::Loop),
            ),
            (
                jump,
                Some("jump"),
                AnimationClip3D::TYPE_NAME,
                clip_bytes(skeleton, 0.25, LoopMode::Once),
            ),
            (
                sprite_clip,
                Some("sprite"),
                SpriteAnimationClip::TYPE_NAME,
                acacia_binary::binary_value::encode(
                    &acacia_binary::to_value(&stored_sprite_clip).unwrap(),
                )
                .unwrap(),
            ),
        ],
    );

    let walker = Uuid::new_v4();
    let sprite = Uuid::new_v4();
    let walker_components: Table = [
        component(
            "acacia.animation.SkeletonRef",
            &[("Skeleton", Value::String(skeleton.to_string()))],
        ),
        component(
            "acacia.animation.Animator3D",
            &[
                ("Graph", Value::String(graph.to_string())),
                ("Speed", Value::Float(1.0)),
                ("LodLevel", Value::Integer(0)),
            ],
        ),
        component(
            "acacia.animation.PoseOutput",
            &[("BoneCount", Value::Integer(1))],
        ),
        component(
            "acacia.animation.SkinningData",
            &[("BoneCount", Value::Integer(1))],
        ),
    ]
    .into_iter()
    .collect();
    let sprite_components: Table = [component(
        "acacia.animation.Animator2D",
        &[
            ("Clip", Value::String(sprite_clip.to_string())),
            ("Speed", Value::Float(1.0)),
        ],
    )]
    .into_iter()
    .collect();
    let world = NodeFile {
        nodes: vec![
            NodeData {
                id: walker,
                name: "Walker".into(),
                order: 0,
                dimension: Some("3d".into()),
                components: walker_components,
                ..minimal_node()
            },
            NodeData {
                id: sprite,
                name: "Sprite".into(),
                order: 1,
                dimension: Some("2d".into()),
                components: sprite_components,
                ..minimal_node()
            },
        ],
        ..minimal_world()
    };
    Project {
        dir,
        world,
        graph,
        revision: compile_descriptor(&authored).unwrap().revision().unwrap(),
        idle,
        jump,
        sprite_clip,
        walker,
        sprite,
    }
}

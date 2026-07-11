use super::*;
use crate::clip::{AnimationClip3D, AnimationClip3DLoader, BoneTrack, LoopMode, RootMotionTrack};
use crate::curve::{AnimationCurve, InterpolationMode, Keyframe};
use crate::graph::node::{CompiledAnimationGraph, GraphNode, MotionMatchConfig};
use crate::graph::parameter::ParameterLayout;
use crate::montage::{BlendCurve, BlendParams, MontageLoader, MontageSection};
use crate::morph::{
    scoped_morph_target_name, MorphTarget, MorphTargetData, MorphTrack, MorphWeights,
};
use crate::motion_matching::database::{
    MotionDatabase, MotionDatabaseLoader, PoseFeature, TrajectoryFeature,
};
use crate::plugin::AnimationPlugin;
use crate::skeleton::BoneTransform;
use crate::sync::SyncGroupConfig;
use crate::tags::{AnimationTag, TagPayload};
use acacia_app::{App, MinimalPlugins};
use acacia_core::{Asset, AssetId, Resource};
use acacia_ecs::{IntoSystem, System, World};
use acacia_loader::{
    AssetError, AssetLoader, Handle, HandleState, LoadContext, MemoryProvider, TomlCatalog,
};
use glam::{Mat4, Quat, Vec3};
use serde::Serialize;

#[derive(Clone)]
struct TestGraphLoader {
    graph: CompiledAnimationGraph,
}

impl AssetLoader for TestGraphLoader {
    type Asset = CompiledAnimationGraph;

    fn load(
        &self,
        _bytes: &[u8],
        _ctx: &mut LoadContext,
    ) -> Result<CompiledAnimationGraph, AssetError> {
        Ok(self.graph.clone())
    }

    fn extensions(&self) -> &[&str] {
        &["acag-test"]
    }
}

fn make_test_skeleton(bone_count: u16) -> Skeleton {
    let parent_indices: Vec<i16> = (0..bone_count as i16)
        .map(|i| if i == 0 { -1 } else { i - 1 })
        .collect();

    let rest_pose: Vec<BoneTransform> = (0..bone_count)
        .map(|i| BoneTransform {
            translation: Vec3::new(0.0, if i == 0 { 0.0 } else { 1.0 }, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        })
        .collect();

    Skeleton::new(
        (0..bone_count).map(|i| format!("Bone{i}")).collect(),
        parent_indices,
        rest_pose,
        vec![Mat4::IDENTITY; bone_count as usize],
    )
}

fn assert_mat4_approx_eq(actual: Mat4, expected: Mat4) {
    for (actual, expected) in actual
        .to_cols_array()
        .into_iter()
        .zip(expected.to_cols_array())
    {
        assert!(
            (actual - expected).abs() < 1e-4,
            "matrix mismatch: actual={actual:?}, expected={expected:?}"
        );
    }
}

fn make_simple_graph() -> CompiledAnimationGraph {
    // A minimal graph: one SampleClip node feeding an Output node.
    CompiledAnimationGraph {
        nodes: vec![
            GraphNode::SampleClip {
                clip_id: AssetId::NIL,
                cursor_offset: 0,
                speed_param: None,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: ParameterLayout::default(),
        clip_references: vec![AssetId::NIL],
        max_concurrent_poses: 4,
        state_size: 4, // 4 bytes for one f32 cursor
        state_metadata: Vec::new(),
    }
}

fn add_test_graph_catalog(server: &mut AssetServer, graph_id: AssetId) {
    let catalog = TomlCatalog::from_toml(&format!(
        r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{graph_id}"
type_name = "CompiledAnimationGraph"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["graphs/test.acag-test"]
"#
    ))
    .unwrap();
    server.add_catalog(catalog);
}

fn loaded_handle<T: Asset + Resource>(id: AssetId, value: T) -> Handle<T> {
    let handle = Handle::new(id);
    handle.set_loading();
    assert!(handle.set_loaded(value));
    handle
}

fn keyframe<T: Serialize>(time: f32, value: T) -> Keyframe<T> {
    Keyframe { time, value }
}

fn make_translation_clip(clip_id: AssetId, x_at_one_second: f32) -> AnimationClip3D {
    let mut clip = AnimationClip3D::new(clip_id, 1.0, 30.0);
    clip.loop_mode = LoopMode::Once;
    clip.tracks.push(BoneTrack {
        bone_index: 0,
        translations: AnimationCurve::new(
            vec![
                keyframe(0.0, Vec3::ZERO),
                keyframe(1.0, Vec3::new(x_at_one_second, 0.0, 0.0)),
            ],
            InterpolationMode::Linear,
        ),
        rotations: AnimationCurve::new(
            vec![keyframe(0.0, Quat::IDENTITY), keyframe(1.0, Quat::IDENTITY)],
            InterpolationMode::Linear,
        ),
        scales: AnimationCurve::new(
            vec![keyframe(0.0, Vec3::ONE), keyframe(1.0, Vec3::ONE)],
            InterpolationMode::Linear,
        ),
    });
    clip
}

fn make_root_motion_clip(clip_id: AssetId, x_at_one_second: f32) -> AnimationClip3D {
    let mut clip = AnimationClip3D::new(clip_id, 1.0, 30.0);
    clip.loop_mode = LoopMode::Once;
    clip.root_motion = Some(RootMotionTrack {
        translations: AnimationCurve::new(
            vec![
                keyframe(0.0, Vec3::ZERO),
                keyframe(1.0, Vec3::new(x_at_one_second, 0.0, 0.0)),
            ],
            InterpolationMode::Linear,
        ),
        rotations: AnimationCurve::new(
            vec![keyframe(0.0, Quat::IDENTITY), keyframe(1.0, Quat::IDENTITY)],
            InterpolationMode::Linear,
        ),
    });
    clip
}

fn server_with_clips(clips: &[AnimationClip3D]) -> AssetServer {
    let mut server = AssetServer::new();
    server.register_loader(AnimationClip3DLoader);
    for clip in clips {
        let bytes = bincode::serialize(clip).expect("serialize clip");
        let handle = server.load_from_bytes::<AnimationClip3D>(clip.skeleton_id, &bytes);
        assert_eq!(handle.state(), HandleState::Loaded);
    }
    server
}

fn add_asset_catalog(server: &mut AssetServer, entries: &[(&str, AssetId, &str)]) {
    let mut catalog = String::from(
        r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"
"#,
    );
    for (index, (key, asset_id, type_name)) in entries.iter().enumerate() {
        catalog.push_str(&format!(
            r#"
[[entries]]
asset_id = "{asset_id}"
type_name = "{type_name}"
content_group = 1
offset = {index}
compressed_size = 0
uncompressed_size = 0
keys = ["{key}"]
"#
        ));
    }
    server.add_catalog(TomlCatalog::from_toml(&catalog).unwrap());
}

#[test]
fn test_evaluate_single_entity_produces_valid_pose() {
    let skeleton = make_test_skeleton(3);
    let graph = make_simple_graph();
    let layout = &graph.parameter_layout;

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, layout);
    let mut pose_output = PoseOutput::new(3);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };
    let entity = Entity::new(0, 1);

    evaluate_single_entity(
        &skeleton,
        &graph,
        &mut animator,
        &mut pose_output,
        &mut skinning,
        AnimationEvalOptions {
            dt: 1.0 / 60.0,
            asset_server: None,
        },
        entity,
    );

    // With no loaded clip asset, SampleClip falls back to the rest pose.
    assert_eq!(pose_output.local_transforms.len(), 3);
    for (i, bt) in pose_output.local_transforms.iter().enumerate() {
        assert_eq!(
            *bt, skeleton.rest_pose[i],
            "bone {i} should match rest pose"
        );
    }

    // Skinning matrices should be computed.
    assert_eq!(skinning.matrices.len(), 3);
}

#[test]
fn test_evaluate_single_entity_samples_loaded_clip() {
    let skeleton = make_test_skeleton(2);
    let clip_id = AssetId::new();
    let clip = make_translation_clip(clip_id, 6.0);
    let graph = CompiledAnimationGraph {
        nodes: vec![
            GraphNode::SampleClip {
                clip_id,
                cursor_offset: 0,
                speed_param: None,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: ParameterLayout::default(),
        clip_references: vec![clip_id],
        max_concurrent_poses: 1,
        state_size: 4,
        state_metadata: Vec::new(),
    };
    let mut server = AssetServer::new();
    server.register_loader(AnimationClip3DLoader);
    let bytes = bincode::serialize(&clip).expect("serialize clip");
    let handle = server.load_from_bytes::<AnimationClip3D>(clip_id, &bytes);
    assert_eq!(handle.state(), HandleState::Loaded);

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &graph.parameter_layout);
    let mut pose_output = PoseOutput::new(2);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };
    let entity = Entity::new(0, 1);

    evaluate_single_entity(
        &skeleton,
        &graph,
        &mut animator,
        &mut pose_output,
        &mut skinning,
        AnimationEvalOptions {
            dt: 0.5,
            asset_server: Some(&server),
        },
        entity,
    );

    assert!((pose_output.local_transforms[0].translation.x - 3.0).abs() < 1e-5);
    assert_eq!(pose_output.local_transforms[1], skeleton.rest_pose[1]);
    assert_eq!(skinning.matrices.len(), 2);
}

#[test]
fn test_evaluate_single_entity_blends_morph_weights_from_output_graph() {
    let skeleton = make_test_skeleton(1);
    let clip_a_id = AssetId::new();
    let clip_b_id = AssetId::new();
    let mut clip_a = make_translation_clip(clip_a_id, 0.0);
    let mut clip_b = make_translation_clip(clip_b_id, 0.0);
    clip_a.morph_tracks.push(MorphTrack {
        target_name: "Smile".to_string(),
        weights: AnimationCurve::new(
            vec![keyframe(0.0, 0.2_f32), keyframe(1.0, 0.2_f32)],
            InterpolationMode::Linear,
        ),
    });
    clip_b.morph_tracks.push(MorphTrack {
        target_name: "Smile".to_string(),
        weights: AnimationCurve::new(
            vec![keyframe(0.0, 1.0_f32), keyframe(1.0, 1.0_f32)],
            InterpolationMode::Linear,
        ),
    });
    let server = server_with_clips(&[clip_a, clip_b]);
    let mut layout = ParameterLayout::default();
    layout.float_names.insert("blend".to_string(), 0);
    let graph = CompiledAnimationGraph {
        nodes: vec![
            GraphNode::SampleClip {
                clip_id: clip_a_id,
                cursor_offset: 0,
                speed_param: None,
                out: 0,
            },
            GraphNode::SampleClip {
                clip_id: clip_b_id,
                cursor_offset: 4,
                speed_param: None,
                out: 1,
            },
            GraphNode::Blend {
                a: 0,
                b: 1,
                alpha_param: 0,
                out: 2,
            },
            GraphNode::Output { input: 2 },
        ],
        parameter_layout: layout.clone(),
        clip_references: vec![clip_a_id, clip_b_id],
        max_concurrent_poses: 3,
        state_size: 8,
        state_metadata: Vec::new(),
    };
    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
    animator.parameters.floats[0] = 0.25;
    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };
    let mut morph_weights = MorphWeights::default();

    evaluate_single_entity_with_outputs(
        &skeleton,
        &graph,
        &mut animator,
        AnimationEvalTargets {
            pose_output: &mut pose_output,
            skinning: &mut skinning,
            root_motion: None,
            morph_weights: Some(&mut morph_weights),
        },
        AnimationEvalOptions {
            dt: 0.5,
            asset_server: Some(&server),
        },
        Entity::new(0, 1),
    );

    let weight = morph_weights.get_weight("Smile");
    assert!((weight - 0.4).abs() < 1e-5);
}

#[test]
fn test_accumulate_morph_deltas_uses_named_weights() {
    let morphs = MorphTargetData {
        vertex_count: 2,
        targets: vec![
            MorphTarget {
                name: "Smile".to_string(),
                position_deltas: vec![[1.0, 0.0, 0.0], [0.0, 2.0, 0.0]],
                normal_deltas: vec![[0.0, 0.5, 0.0], [0.0, 0.0, 0.5]],
            },
            MorphTarget {
                name: "Blink".to_string(),
                position_deltas: vec![[0.0, 0.0, 4.0], [0.0, 0.0, 8.0]],
                normal_deltas: vec![[0.0, 0.0, 0.0], [0.0, 0.0, 0.0]],
            },
        ],
    };
    let mut weights = MorphWeights::new();
    weights.set_weight("Smile", 0.25);
    weights.set_weight("Blink", 0.5);

    let (positions, normals) = accumulate_morph_deltas(&morphs, &weights, 2).unwrap();

    assert_eq!(positions[0], [0.25, 0.0, 2.0]);
    assert_eq!(positions[1], [0.0, 0.5, 4.0]);
    assert_eq!(normals[0], [0.0, 0.125, 0.0]);
    assert_eq!(normals[1], [0.0, 0.0, 0.125]);
}

#[test]
fn test_evaluate_single_entity_updates_animation_tags_from_sampled_clips() {
    let skeleton = make_test_skeleton(1);
    let clip_id = AssetId::new();
    let mut clip = make_translation_clip(clip_id, 4.0);
    clip.tags.push(AnimationTag {
        name: "attack".to_string(),
        start_time: 0.25,
        end_time: 0.75,
        payload: TagPayload::None,
    });
    let server = server_with_clips(&[clip]);
    let graph = CompiledAnimationGraph {
        nodes: vec![
            GraphNode::SampleClip {
                clip_id,
                cursor_offset: 0,
                speed_param: None,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: ParameterLayout::default(),
        clip_references: vec![clip_id],
        max_concurrent_poses: 1,
        state_size: 4,
        state_metadata: Vec::new(),
    };

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &graph.parameter_layout);
    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };

    evaluate_single_entity(
        &skeleton,
        &graph,
        &mut animator,
        &mut pose_output,
        &mut skinning,
        AnimationEvalOptions {
            dt: 0.5,
            asset_server: Some(&server),
        },
        Entity::new(0, 1),
    );
    assert!(animator.is_tag_active("attack"));

    evaluate_single_entity(
        &skeleton,
        &graph,
        &mut animator,
        &mut pose_output,
        &mut skinning,
        AnimationEvalOptions {
            dt: 0.5,
            asset_server: Some(&server),
        },
        Entity::new(0, 1),
    );
    assert!(!animator.is_tag_active("attack"));
}

#[test]
fn test_runtime_montage_tags_root_motion_and_pose_integrate() {
    let skeleton = make_test_skeleton(1);
    let source_id = AssetId::new();
    let montage_clip_id = AssetId::new();
    let montage_id = AssetId::new();
    let source = make_translation_clip(source_id, 0.0);
    let mut montage_clip = make_root_motion_clip(montage_clip_id, 4.0);
    montage_clip.tracks.push(BoneTrack {
        bone_index: 0,
        translations: AnimationCurve::new(
            vec![
                keyframe(0.0, Vec3::ZERO),
                keyframe(1.0, Vec3::new(4.0, 0.0, 0.0)),
            ],
            InterpolationMode::Linear,
        ),
        rotations: AnimationCurve::new(
            vec![keyframe(0.0, Quat::IDENTITY), keyframe(1.0, Quat::IDENTITY)],
            InterpolationMode::Linear,
        ),
        scales: AnimationCurve::new(
            vec![keyframe(0.0, Vec3::ONE), keyframe(1.0, Vec3::ONE)],
            InterpolationMode::Linear,
        ),
    });
    montage_clip.tags.push(AnimationTag {
        name: "attack".to_string(),
        start_time: 0.25,
        end_time: 0.75,
        payload: TagPayload::None,
    });
    let montage = Montage {
        slot: "UpperBody".to_string(),
        sections: vec![MontageSection {
            name: "Attack".to_string(),
            clip_id: montage_clip_id,
            clip_start: 0.0,
            clip_end: 1.0,
            next_section: None,
            speed: 1.0,
        }],
        duration: 1.0,
        blend_in: BlendParams {
            duration: 0.0,
            curve: BlendCurve::Linear,
        },
        blend_out: BlendParams {
            duration: 0.0,
            curve: BlendCurve::Linear,
        },
        blend_out_trigger: 0.0,
        root_motion: true,
        tags: Vec::new(),
    };

    let mut server = AssetServer::new();
    server.register_loader(AnimationClip3DLoader);
    server.register_loader(MontageLoader);
    add_asset_catalog(
        &mut server,
        &[
            ("clips/source.acaciadata", source_id, "AnimationClip3D"),
            (
                "clips/montage.acaciadata",
                montage_clip_id,
                "AnimationClip3D",
            ),
            ("montages/attack.acmontage", montage_id, "Montage"),
        ],
    );
    for clip in [&source, &montage_clip] {
        let bytes = bincode::serialize(clip).expect("serialize clip");
        let handle = server.load_from_bytes::<AnimationClip3D>(clip.skeleton_id, &bytes);
        assert_eq!(handle.state(), HandleState::Loaded);
    }
    let montage_bytes = bincode::serialize(&montage).expect("serialize montage");
    let montage_handle = server.load_from_bytes::<Montage>(montage_id, &montage_bytes);
    server.process_dependencies();
    assert_eq!(montage_handle.state(), HandleState::Loaded);

    let graph = CompiledAnimationGraph {
        nodes: vec![
            GraphNode::SampleClip {
                clip_id: source_id,
                cursor_offset: 0,
                speed_param: None,
                out: 0,
            },
            GraphNode::MontageSlot {
                slot_name: "UpperBody".to_string(),
                source: 0,
                out: 1,
                mask: None,
            },
            GraphNode::Output { input: 1 },
        ],
        parameter_layout: ParameterLayout::default(),
        clip_references: vec![source_id, montage_clip_id],
        max_concurrent_poses: 2,
        state_size: 4,
        state_metadata: Vec::new(),
    };

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &graph.parameter_layout);
    animator.play_montage(&montage, montage_id, 1.0);
    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };
    let mut root_motion = RootMotionDelta::default();

    evaluate_single_entity_with_outputs(
        &skeleton,
        &graph,
        &mut animator,
        AnimationEvalTargets {
            pose_output: &mut pose_output,
            skinning: &mut skinning,
            root_motion: Some(&mut root_motion),
            morph_weights: None,
        },
        AnimationEvalOptions {
            dt: 0.5,
            asset_server: Some(&server),
        },
        Entity::new(0, 1),
    );

    assert!(animator.is_tag_active("attack"));
    assert!((pose_output.local_transforms[0].translation.x - 2.0).abs() < 1e-5);
    assert!((root_motion.translation.x - 2.0).abs() < 1e-5);
}

#[test]
fn test_runtime_motion_match_uses_lod_query_rate() {
    let skeleton = make_test_skeleton(1);
    let clip_id = AssetId::new();
    let db_id = AssetId::new();
    let clip = make_translation_clip(clip_id, 4.0);
    let database = MotionDatabase {
        skeleton_id: AssetId::NIL,
        clip_ids: vec![clip_id],
        pose_features: vec![PoseFeature::default()],
        trajectory_features: vec![TrajectoryFeature::default()],
        clip_indices: vec![0],
        clip_times: vec![0.0],
        tags: vec![0],
        tag_names: Vec::new(),
        sample_rate: 30.0,
        frame_count: 1,
    };

    let mut server = AssetServer::new();
    server.register_loader(AnimationClip3DLoader);
    server.register_loader(MotionDatabaseLoader);
    add_asset_catalog(
        &mut server,
        &[
            ("clips/motion.acaciadata", clip_id, "AnimationClip3D"),
            ("motion/database.acmotiondb", db_id, "MotionDatabase"),
        ],
    );
    let clip_bytes = bincode::serialize(&clip).expect("serialize clip");
    let clip_handle = server.load_from_bytes::<AnimationClip3D>(clip_id, &clip_bytes);
    assert_eq!(clip_handle.state(), HandleState::Loaded);
    let database_bytes = bincode::serialize(&database).expect("serialize motion database");
    let database_handle = server.load_from_bytes::<MotionDatabase>(db_id, &database_bytes);
    server.process_dependencies();
    assert_eq!(database_handle.state(), HandleState::Loaded);

    let graph = CompiledAnimationGraph {
        nodes: vec![
            GraphNode::MotionMatch {
                db_id,
                config: MotionMatchConfig {
                    pose_weight: 1.0,
                    trajectory_weight: 1.0,
                    query_rate: 1,
                    inertialize_duration: 0.0,
                    change_threshold: 0.0,
                    async_queries: false,
                },
                state_offset: 0,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: ParameterLayout::default(),
        clip_references: vec![clip_id],
        max_concurrent_poses: 1,
        state_size: 16,
        state_metadata: Vec::new(),
    };
    let lod_config = MotionMatchLodConfig {
        lod0_query_rate: 1,
        lod1_query_rate: 4,
        lod2_fallback: true,
    };
    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &graph.parameter_layout);
    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };

    evaluate_single_entity_with_runtime(
        &skeleton,
        &graph,
        &mut animator,
        AnimationEvalTargets {
            pose_output: &mut pose_output,
            skinning: &mut skinning,
            root_motion: None,
            morph_weights: None,
        },
        AnimationEvalOptions {
            dt: 0.5,
            asset_server: Some(&server),
        },
        Entity::new(0, 1),
        None,
        None,
        None,
        1,
        Some(&lod_config),
        None,
    );

    let query_counter = u16::from_le_bytes([
        animator.graph_instance.state[14],
        animator.graph_instance.state[15],
    ]);
    assert_eq!(query_counter, 3);
    assert!((pose_output.local_transforms[0].translation.x - 2.0).abs() < 1e-5);
}

#[test]
fn test_evaluate_single_entity_keeps_raw_cursor_for_pingpong_clip() {
    let skeleton = make_test_skeleton(1);
    let clip_id = AssetId::new();
    let mut clip = make_translation_clip(clip_id, 10.0);
    clip.loop_mode = LoopMode::PingPong;
    let graph = CompiledAnimationGraph {
        nodes: vec![
            GraphNode::SampleClip {
                clip_id,
                cursor_offset: 0,
                speed_param: None,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: ParameterLayout::default(),
        clip_references: vec![clip_id],
        max_concurrent_poses: 1,
        state_size: 4,
        state_metadata: Vec::new(),
    };
    let mut server = AssetServer::new();
    server.register_loader(AnimationClip3DLoader);
    let bytes = bincode::serialize(&clip).expect("serialize clip");
    let handle = server.load_from_bytes::<AnimationClip3D>(clip_id, &bytes);
    assert_eq!(handle.state(), HandleState::Loaded);

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &graph.parameter_layout);
    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };
    let entity = Entity::new(0, 1);

    evaluate_single_entity(
        &skeleton,
        &graph,
        &mut animator,
        &mut pose_output,
        &mut skinning,
        AnimationEvalOptions {
            dt: 1.25,
            asset_server: Some(&server),
        },
        entity,
    );

    let cursor_bytes: [u8; 4] = animator.graph_instance.state[0..4].try_into().unwrap();
    let cursor = f32::from_le_bytes(cursor_bytes);
    assert!((cursor - 1.25).abs() < 1e-6);
    assert!((pose_output.local_transforms[0].translation.x - 7.5).abs() < 1e-5);
}

#[test]
fn test_evaluate_single_entity_writes_root_motion_delta() {
    let skeleton = make_test_skeleton(1);
    let clip_id = AssetId::new();
    let clip = make_root_motion_clip(clip_id, 4.0);
    let server = server_with_clips(&[clip]);
    let graph = CompiledAnimationGraph {
        nodes: vec![
            GraphNode::SampleClip {
                clip_id,
                cursor_offset: 0,
                speed_param: None,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: ParameterLayout::default(),
        clip_references: vec![clip_id],
        max_concurrent_poses: 1,
        state_size: 4,
        state_metadata: Vec::new(),
    };

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &graph.parameter_layout);
    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };
    let mut root_motion = RootMotionDelta::default();

    evaluate_single_entity_with_outputs(
        &skeleton,
        &graph,
        &mut animator,
        AnimationEvalTargets {
            pose_output: &mut pose_output,
            skinning: &mut skinning,
            root_motion: Some(&mut root_motion),
            morph_weights: None,
        },
        AnimationEvalOptions {
            dt: 0.5,
            asset_server: Some(&server),
        },
        Entity::new(0, 1),
    );

    assert!((root_motion.translation.x - 2.0).abs() < 1e-5);
    assert_eq!(root_motion.rotation, Quat::IDENTITY);
    assert_eq!(pose_output.local_transforms[0].translation, Vec3::ZERO);
}

#[test]
fn test_evaluate_single_entity_writes_full_loop_root_motion_delta() {
    let skeleton = make_test_skeleton(1);
    let clip_id = AssetId::new();
    let mut clip = make_root_motion_clip(clip_id, 1.0);
    clip.loop_mode = LoopMode::Loop;
    let server = server_with_clips(&[clip]);
    let graph = CompiledAnimationGraph {
        nodes: vec![
            GraphNode::SampleClip {
                clip_id,
                cursor_offset: 0,
                speed_param: None,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: ParameterLayout::default(),
        clip_references: vec![clip_id],
        max_concurrent_poses: 1,
        state_size: 4,
        state_metadata: Vec::new(),
    };

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &graph.parameter_layout);
    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };
    let mut root_motion = RootMotionDelta::default();

    evaluate_single_entity_with_outputs(
        &skeleton,
        &graph,
        &mut animator,
        AnimationEvalTargets {
            pose_output: &mut pose_output,
            skinning: &mut skinning,
            root_motion: Some(&mut root_motion),
            morph_weights: None,
        },
        AnimationEvalOptions {
            dt: 1.0,
            asset_server: Some(&server),
        },
        Entity::new(0, 1),
    );

    assert!((root_motion.translation.x - 1.0).abs() < 1e-5);
}

#[test]
fn test_evaluate_single_entity_blend_space_1d_blends_root_motion_delta() {
    let skeleton = make_test_skeleton(1);
    let slow_id = AssetId::new();
    let fast_id = AssetId::new();
    let slow = make_root_motion_clip(slow_id, 2.0);
    let fast = make_root_motion_clip(fast_id, 6.0);
    let server = server_with_clips(&[slow, fast]);

    let mut layout = ParameterLayout::default();
    layout.float_names.insert("speed".into(), 0);
    let graph = CompiledAnimationGraph {
        nodes: vec![
            GraphNode::BlendSpace1D {
                entries: vec![
                    crate::graph::node::BlendEntry1D {
                        position: 0.0,
                        clip_id: slow_id,
                        cursor_offset: 0,
                    },
                    crate::graph::node::BlendEntry1D {
                        position: 1.0,
                        clip_id: fast_id,
                        cursor_offset: 4,
                    },
                ],
                param: 0,
                sync: None,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: layout.clone(),
        clip_references: vec![slow_id, fast_id],
        max_concurrent_poses: 1,
        state_size: 8,
        state_metadata: Vec::new(),
    };

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
    assert!(animator.set_float(&layout, "speed", 0.5));
    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };
    let mut root_motion = RootMotionDelta::default();

    evaluate_single_entity_with_outputs(
        &skeleton,
        &graph,
        &mut animator,
        AnimationEvalTargets {
            pose_output: &mut pose_output,
            skinning: &mut skinning,
            root_motion: Some(&mut root_motion),
            morph_weights: None,
        },
        AnimationEvalOptions {
            dt: 0.5,
            asset_server: Some(&server),
        },
        Entity::new(0, 1),
    );

    assert!((root_motion.translation.x - 2.0).abs() < 1e-5);
}

#[test]
fn test_evaluate_single_entity_blend_space_2d_blends_root_motion_delta() {
    let skeleton = make_test_skeleton(1);
    let left_id = AssetId::new();
    let right_id = AssetId::new();
    let left = make_root_motion_clip(left_id, 2.0);
    let right = make_root_motion_clip(right_id, 6.0);
    let server = server_with_clips(&[left, right]);

    let mut layout = ParameterLayout::default();
    layout.float_names.insert("x".into(), 0);
    layout.float_names.insert("y".into(), 1);
    let graph = CompiledAnimationGraph {
        nodes: vec![
            GraphNode::BlendSpace2D {
                entries: vec![
                    crate::graph::node::BlendEntry2D {
                        position: [0.0, 0.0],
                        clip_id: left_id,
                        cursor_offset: 0,
                    },
                    crate::graph::node::BlendEntry2D {
                        position: [1.0, 0.0],
                        clip_id: right_id,
                        cursor_offset: 4,
                    },
                ],
                param_x: 0,
                param_y: 1,
                sync: None,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: layout.clone(),
        clip_references: vec![left_id, right_id],
        max_concurrent_poses: 1,
        state_size: 8,
        state_metadata: Vec::new(),
    };

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
    assert!(animator.set_float(&layout, "x", 0.5));
    assert!(animator.set_float(&layout, "y", 0.0));
    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };
    let mut root_motion = RootMotionDelta::default();

    evaluate_single_entity_with_outputs(
        &skeleton,
        &graph,
        &mut animator,
        AnimationEvalTargets {
            pose_output: &mut pose_output,
            skinning: &mut skinning,
            root_motion: Some(&mut root_motion),
            morph_weights: None,
        },
        AnimationEvalOptions {
            dt: 0.5,
            asset_server: Some(&server),
        },
        Entity::new(0, 1),
    );

    assert!((root_motion.translation.x - 2.0).abs() < 1e-5);
}

#[test]
fn test_evaluate_single_entity_select_outputs_selected_root_motion_delta() {
    let skeleton = make_test_skeleton(1);
    let a_id = AssetId::new();
    let b_id = AssetId::new();
    let a = make_root_motion_clip(a_id, 2.0);
    let b = make_root_motion_clip(b_id, 10.0);
    let server = server_with_clips(&[a, b]);

    let mut layout = ParameterLayout::default();
    layout.int_names.insert("choice".into(), 0);
    let graph = CompiledAnimationGraph {
        nodes: vec![
            GraphNode::SampleClip {
                clip_id: a_id,
                cursor_offset: 0,
                speed_param: None,
                out: 0,
            },
            GraphNode::SampleClip {
                clip_id: b_id,
                cursor_offset: 4,
                speed_param: None,
                out: 1,
            },
            GraphNode::Select {
                condition_param: 0,
                branches: vec![0, 1],
                out: 2,
            },
            GraphNode::Output { input: 2 },
        ],
        parameter_layout: layout.clone(),
        clip_references: vec![a_id, b_id],
        max_concurrent_poses: 3,
        state_size: 8,
        state_metadata: Vec::new(),
    };

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
    assert!(animator.set_int(&layout, "choice", 0));
    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };
    let mut root_motion = RootMotionDelta::default();

    evaluate_single_entity_with_outputs(
        &skeleton,
        &graph,
        &mut animator,
        AnimationEvalTargets {
            pose_output: &mut pose_output,
            skinning: &mut skinning,
            root_motion: Some(&mut root_motion),
            morph_weights: None,
        },
        AnimationEvalOptions {
            dt: 0.5,
            asset_server: Some(&server),
        },
        Entity::new(0, 1),
    );

    assert!((root_motion.translation.x - 1.0).abs() < 1e-5);
}

#[test]
fn test_apply_root_motion_to_transform_mode() {
    let delta = RootMotionDelta {
        translation: Vec3::new(0.0, 0.0, 2.0),
        rotation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
    };
    let mut transform = LocalTransform3D {
        position: Vec3::new(1.0, 0.0, 0.0),
        rotation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
        scale: Vec3::ONE,
    };

    apply_root_motion_to_transform(RootMotionMode::Transform, &delta, &mut transform);

    assert!((transform.position.x - 3.0).abs() < 1e-5);
    assert!((transform.position.z - 0.0).abs() < 1e-5);
    let forward = transform.rotation * Vec3::Z;
    assert!((forward.x - 0.0).abs() < 1e-5);
    assert!((forward.z + 1.0).abs() < 1e-5);
}

#[test]
fn test_apply_root_motion_ignores_non_transform_modes() {
    let delta = RootMotionDelta {
        translation: Vec3::new(1.0, 0.0, 0.0),
        rotation: Quat::from_rotation_y(1.0),
    };
    let mut transform = LocalTransform3D::identity();

    apply_root_motion_to_transform(RootMotionMode::None, &delta, &mut transform);

    assert_eq!(transform, LocalTransform3D::identity());
}

#[test]
fn test_apply_root_motion_updates_global_transform_for_same_frame_rendering() {
    let delta = RootMotionDelta {
        translation: Vec3::new(3.0, 0.0, 0.0),
        rotation: Quat::IDENTITY,
    };
    let mut global = GlobalTransform3D {
        position: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };

    apply_root_motion_to_global(RootMotionMode::Transform, &delta, &mut global);

    assert!((global.position.x - 3.0).abs() < 1e-5);
}

#[test]
fn test_root_motion_propagates_descendant_globals_for_same_frame_rendering() {
    let mut world = World::new();
    world.register_component::<Animator3D>("Animator3D");
    world.register_component::<RootMotionDelta>("RootMotionDelta");
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<Parent>("Parent");
    world.register_component::<SocketAttachment>("SocketAttachment");

    let parent = world.spawn();
    world.add_component(
        parent,
        LocalTransform3D {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::splat(2.0),
        },
    );
    world.add_component(parent, GlobalTransform3D::identity());

    let animated = world.spawn();
    let mut animator = Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default());
    animator.root_motion_mode = RootMotionMode::Transform;
    world.add_component(animated, animator);
    world.add_component(
        animated,
        RootMotionDelta {
            translation: Vec3::new(1.0, 0.0, 0.0),
            rotation: Quat::IDENTITY,
        },
    );
    world.add_component(
        animated,
        LocalTransform3D {
            position: Vec3::new(1.0, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(animated, GlobalTransform3D::identity());
    world.add_component(animated, Parent(parent));

    let child = world.spawn();
    world.add_component(
        child,
        LocalTransform3D {
            position: Vec3::new(0.0, 0.0, 1.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(child, GlobalTransform3D::identity());
    world.add_component(child, Parent(animated));

    let mut apply_root_motion = root_motion_apply.into_system();
    apply_root_motion.initialize(&mut world);
    apply_root_motion.run(&mut world);

    let mut propagate = animation_transform_propagate.into_system();
    propagate.initialize(&mut world);
    propagate.run(&mut world);

    let animated_global = world
        .get_component::<GlobalTransform3D>(animated)
        .expect("animated global should be propagated");
    assert!((animated_global.position.x - 4.0).abs() < 1e-5);

    let child_global = world
        .get_component::<GlobalTransform3D>(child)
        .expect("child global should be propagated");
    assert!((child_global.position.x - 4.0).abs() < 1e-5);
    assert!((child_global.position.z - 2.0).abs() < 1e-5);
}

#[test]
fn test_clear_root_motion_resets_previous_delta() {
    let mut delta = RootMotionDelta {
        translation: Vec3::new(3.0, 0.0, 0.0),
        rotation: Quat::from_rotation_y(0.5),
    };
    let mut maybe_delta = Some(&mut delta);

    clear_root_motion(&mut maybe_delta);

    assert_eq!(delta.translation, Vec3::ZERO);
    assert_eq!(delta.rotation, Quat::IDENTITY);
}

#[test]
fn missing_skin_clears_stale_skinned_renderer_output() {
    let mut world = World::new();
    world.register_component::<SkinRef>("SkinRef");
    world.register_component::<SkinningData>("SkinningData");
    world.register_component::<SkinnedMeshRenderer>("SkinnedMeshRenderer3D");
    world.insert_resource(AssetServer::new());

    let entity = world.spawn();
    world.add_component(
        entity,
        SkinRef {
            skin: Handle::new(AssetId::new()),
        },
    );
    world.add_component(
        entity,
        SkinningData {
            matrices: vec![Mat4::IDENTITY],
        },
    );
    world.add_component(
        entity,
        SkinnedMeshRenderer {
            skin_matrices: vec![Mat4::IDENTITY],
            influences: vec![Default::default()],
            ..Default::default()
        },
    );

    let mut sync = sync_skinned_mesh_renderers.into_system();
    sync.initialize(&mut world);
    sync.run(&mut world);

    let renderer = world.get_component::<SkinnedMeshRenderer>(entity).unwrap();
    assert!(renderer.skin_matrices.is_empty());
    assert!(renderer.influences.is_empty());
}

#[test]
fn missing_morph_asset_clears_stale_skinned_morph_output() {
    let mut world = World::new();
    world.register_component::<MorphTargetRef>("MorphTargetRef");
    world.register_component::<MorphWeights>("MorphWeights");
    world.register_component::<MeshFilter>("MeshFilter3D");
    world.register_component::<SkinnedMeshRenderer>("SkinnedMeshRenderer3D");
    world.insert_resource(AssetServer::new());

    let entity = world.spawn();
    world.add_component(
        entity,
        MorphTargetRef {
            morphs: Handle::new(AssetId::new()),
        },
    );
    world.add_component(
        entity,
        MorphWeights {
            weights: vec![("Smile".to_string(), 1.0)],
        },
    );
    world.add_component(
        entity,
        MeshFilter {
            mesh: Handle::new(AssetId::NIL),
            lod_meshes: Vec::new(),
        },
    );
    world.add_component(
        entity,
        SkinnedMeshRenderer {
            morph_position_deltas: vec![[1.0, 0.0, 0.0]],
            morph_normal_deltas: vec![[0.0, 1.0, 0.0]],
            ..Default::default()
        },
    );

    let mut sync = sync_morph_targets_to_render.into_system();
    sync.initialize(&mut world);
    sync.run(&mut world);

    let renderer = world.get_component::<SkinnedMeshRenderer>(entity).unwrap();
    assert!(renderer.morph_position_deltas.is_empty());
    assert!(renderer.morph_normal_deltas.is_empty());
}

#[test]
fn static_morph_override_replaces_and_destroys_previous_gpu_buffer() {
    let mut app = App::new();
    if acacia_gpu::GpuPlugin::try_build(&mut app).is_err() {
        eprintln!("skipping morph buffer lifetime test: no adapter available");
        return;
    }
    app.world
        .register_component::<MorphTargetRef>("MorphTargetRef");
    app.world.register_component::<MorphWeights>("MorphWeights");
    app.world.register_component::<MeshFilter>("MeshFilter3D");
    app.world.insert_resource(AssetServer::new());
    app.world.insert_resource(MeshVertexOverrideStore::new());

    let mesh = acacia_mesh::cube_mesh();
    let vertex_count = mesh.vertex_count() as usize;
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        MorphTargetRef {
            morphs: loaded_handle(
                AssetId::new(),
                MorphTargetData {
                    vertex_count: vertex_count as u32,
                    targets: vec![MorphTarget {
                        name: "Smile".to_string(),
                        position_deltas: vec![[0.1, 0.0, 0.0]; vertex_count],
                        normal_deltas: vec![[0.0, 0.0, 0.0]; vertex_count],
                    }],
                },
            ),
        },
    );
    app.world.add_component(
        entity,
        MorphWeights {
            weights: vec![("Smile".to_string(), 1.0)],
        },
    );
    app.world.add_component(
        entity,
        MeshFilter {
            mesh: loaded_handle(AssetId::new(), mesh),
            lod_meshes: Vec::new(),
        },
    );

    let mut sync = sync_morph_targets_to_render.into_system();
    sync.initialize(&mut app.world);
    sync.run(&mut app.world);
    let first = app
        .world
        .resource::<MeshVertexOverrideStore>()
        .get(entity)
        .expect("first morph buffer should be published");
    assert!(app.world.resource::<BufferStore>().get(first).is_ok());

    sync.run(&mut app.world);
    let second = app
        .world
        .resource::<MeshVertexOverrideStore>()
        .get(entity)
        .expect("replacement morph buffer should be published");
    assert_ne!(first, second);
    assert!(app.world.resource::<BufferStore>().get(first).is_err());
    assert!(app.world.resource::<BufferStore>().get(second).is_ok());

    app.world
        .get_component_mut::<MorphWeights>(entity)
        .unwrap()
        .weights
        .clear();
    sync.run(&mut app.world);
    assert!(app
        .world
        .resource::<MeshVertexOverrideStore>()
        .get(entity)
        .is_none());
    assert!(app.world.resource::<BufferStore>().get(second).is_err());
}

#[test]
fn transform_animation_targets_bind_to_their_own_instance_controller() {
    let mut world = World::new();
    world.register_component::<PoseOutput>("PoseOutput");
    world.register_component::<Animator3D>("Animator3D");
    world.register_component::<SkeletonRef>("SkeletonRef");
    world.register_component::<SkinRef>("SkinRef");
    world.register_component::<TransformAnimationTarget3D>("TransformAnimationTarget3D");
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.register_component::<Parent>("Parent");
    world.register_component::<MorphWeights>("MorphWeights");
    world.register_component::<MorphTargetRef>("MorphTargetRef");
    world.register_component::<SkinningData>("SkinningData");
    world.insert_resource(AnimationControllerOutputCache::default());

    let skeleton = make_test_skeleton(1);

    let controller_a = world.spawn();
    world.add_component(
        controller_a,
        SkeletonRef {
            skeleton: loaded_handle(AssetId::new(), skeleton.clone()),
        },
    );
    world.add_component(
        controller_a,
        Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default()),
    );
    world.add_component(
        controller_a,
        PoseOutput {
            local_transforms: vec![BoneTransform {
                translation: Vec3::new(10.0, 0.0, 0.0),
                rotation: Quat::from_rotation_y(0.25),
                scale: Vec3::splat(2.0),
            }],
        },
    );
    world.add_component(
        controller_a,
        MorphWeights {
            weights: vec![("Smile".to_string(), 0.25)],
        },
    );
    world.add_component(
        controller_a,
        SkinningData {
            matrices: vec![Mat4::from_translation(Vec3::X)],
        },
    );

    let controller_b = world.spawn();
    world.add_component(
        controller_b,
        SkeletonRef {
            skeleton: loaded_handle(AssetId::new(), skeleton),
        },
    );
    world.add_component(
        controller_b,
        Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default()),
    );
    world.add_component(
        controller_b,
        PoseOutput {
            local_transforms: vec![BoneTransform {
                translation: Vec3::new(20.0, 0.0, 0.0),
                rotation: Quat::from_rotation_y(0.5),
                scale: Vec3::splat(3.0),
            }],
        },
    );
    world.add_component(
        controller_b,
        MorphWeights {
            weights: vec![("Smile".to_string(), 0.75)],
        },
    );
    world.add_component(
        controller_b,
        SkinningData {
            matrices: vec![Mat4::from_translation(Vec3::Y)],
        },
    );

    let controller_unready = world.spawn();
    world.add_component(controller_unready, Parent(controller_a));
    world.add_component(
        controller_unready,
        SkeletonRef {
            skeleton: Handle::new(AssetId::new()),
        },
    );
    world.add_component(
        controller_unready,
        Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default()),
    );
    world.add_component(
        controller_unready,
        PoseOutput {
            local_transforms: vec![BoneTransform {
                translation: Vec3::new(30.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            }],
        },
    );

    let controller_disabled = world.spawn();
    world.add_component(controller_disabled, Parent(controller_a));
    world.add_component(
        controller_disabled,
        SkeletonRef {
            skeleton: loaded_handle(AssetId::new(), make_test_skeleton(1)),
        },
    );
    let mut disabled_animator = Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default());
    disabled_animator.enabled = false;
    world.add_component(controller_disabled, disabled_animator);
    world.add_component(
        controller_disabled,
        PoseOutput {
            local_transforms: vec![BoneTransform {
                translation: Vec3::new(40.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            }],
        },
    );

    let target_a = world.spawn();
    world.add_component(target_a, Parent(controller_a));
    world.add_component(
        target_a,
        TransformAnimationTarget3D {
            bone_index: 0,
            import_scale: 1.5,
        },
    );
    world.add_component(target_a, LocalTransform3D::identity());
    world.add_component(target_a, MorphWeights::default());
    world.add_component(
        target_a,
        MorphTargetRef {
            morphs: Handle::new(AssetId::NIL),
        },
    );
    world.add_component(
        target_a,
        SkinningData {
            matrices: Vec::new(),
        },
    );
    world.add_component(
        target_a,
        SkinRef {
            skin: Handle::new(AssetId::NIL),
        },
    );

    let target_b = world.spawn();
    world.add_component(target_b, Parent(controller_b));
    world.add_component(
        target_b,
        TransformAnimationTarget3D {
            bone_index: 0,
            import_scale: 1.0,
        },
    );

    let target_unready = world.spawn();
    world.add_component(target_unready, Parent(controller_unready));
    world.add_component(
        target_unready,
        TransformAnimationTarget3D {
            bone_index: 0,
            import_scale: 1.0,
        },
    );

    let target_disabled = world.spawn();
    world.add_component(target_disabled, Parent(controller_disabled));
    world.add_component(
        target_disabled,
        TransformAnimationTarget3D {
            bone_index: 0,
            import_scale: 1.0,
        },
    );
    world.add_component(
        target_disabled,
        LocalTransform3D {
            position: Vec3::new(6.0, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(
        target_disabled,
        MorphWeights {
            weights: vec![("Frozen".to_string(), 0.6)],
        },
    );
    world.add_component(
        target_disabled,
        MorphTargetRef {
            morphs: Handle::new(AssetId::NIL),
        },
    );
    world.add_component(
        target_disabled,
        SkinningData {
            matrices: vec![Mat4::from_translation(Vec3::NEG_Z)],
        },
    );
    world.add_component(
        target_disabled,
        SkinRef {
            skin: Handle::new(AssetId::NIL),
        },
    );
    world.add_component(
        target_unready,
        LocalTransform3D {
            position: Vec3::new(5.0, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(
        target_unready,
        MorphWeights {
            weights: vec![("Stale".to_string(), 1.0)],
        },
    );
    world.add_component(
        target_unready,
        MorphTargetRef {
            morphs: Handle::new(AssetId::NIL),
        },
    );
    world.add_component(
        target_unready,
        SkinningData {
            matrices: vec![Mat4::IDENTITY],
        },
    );
    world.add_component(
        target_unready,
        SkinRef {
            skin: Handle::new(AssetId::NIL),
        },
    );
    world.add_component(target_b, LocalTransform3D::identity());
    world.add_component(target_b, MorphWeights::default());
    world.add_component(
        target_b,
        MorphTargetRef {
            morphs: Handle::new(AssetId::NIL),
        },
    );
    world.add_component(
        target_b,
        SkinningData {
            matrices: Vec::new(),
        },
    );
    world.add_component(
        target_b,
        SkinRef {
            skin: Handle::new(AssetId::NIL),
        },
    );

    let target_manual = world.spawn();
    world.add_component(
        target_manual,
        MorphWeights {
            weights: vec![("Manual".to_string(), 0.4)],
        },
    );
    world.add_component(
        target_manual,
        MorphTargetRef {
            morphs: Handle::new(AssetId::NIL),
        },
    );
    world.add_component(
        target_manual,
        SkinningData {
            matrices: vec![Mat4::from_translation(Vec3::Z)],
        },
    );
    world.add_component(
        target_manual,
        SkinRef {
            skin: Handle::new(AssetId::NIL),
        },
    );

    let mut collect = collect_animation_controller_outputs.into_system();
    collect.initialize(&mut world);
    collect.run(&mut world);

    let mut apply = apply_transform_animation_targets.into_system();
    apply.initialize(&mut world);
    apply.run(&mut world);

    assert_eq!(
        world
            .get_component::<LocalTransform3D>(target_a)
            .unwrap()
            .position,
        Vec3::new(15.0, 0.0, 0.0)
    );
    assert_eq!(
        world
            .get_component::<LocalTransform3D>(target_a)
            .unwrap()
            .scale,
        Vec3::splat(3.0)
    );
    assert_eq!(
        world
            .get_component::<LocalTransform3D>(target_b)
            .unwrap()
            .position,
        Vec3::new(20.0, 0.0, 0.0)
    );
    assert_eq!(
        world
            .get_component::<MorphWeights>(target_a)
            .unwrap()
            .get_weight("Smile"),
        0.25
    );
    assert_eq!(
        world
            .get_component::<MorphWeights>(target_b)
            .unwrap()
            .get_weight("Smile"),
        0.75
    );
    let target_a_model =
        local_transform_to_mat4(*world.get_component::<LocalTransform3D>(target_a).unwrap());
    let target_a_skin = world
        .get_component::<SkinningData>(target_a)
        .unwrap()
        .matrices[0];
    assert_mat4_approx_eq(
        target_a_model * target_a_skin,
        Mat4::from_scale(Vec3::splat(1.5)) * Mat4::from_translation(Vec3::X),
    );
    let target_b_model =
        local_transform_to_mat4(*world.get_component::<LocalTransform3D>(target_b).unwrap());
    let target_b_skin = world
        .get_component::<SkinningData>(target_b)
        .unwrap()
        .matrices[0];
    assert_mat4_approx_eq(
        target_b_model * target_b_skin,
        Mat4::from_translation(Vec3::Y),
    );
    assert_eq!(
        world
            .get_component::<LocalTransform3D>(target_unready)
            .unwrap()
            .position,
        Vec3::new(5.0, 0.0, 0.0)
    );
    assert_eq!(
        world
            .get_component::<LocalTransform3D>(target_disabled)
            .unwrap()
            .position,
        Vec3::new(6.0, 0.0, 0.0)
    );
    assert!(world
        .get_component::<MorphWeights>(target_unready)
        .unwrap()
        .weights
        .is_empty());
    assert!(world
        .get_component::<SkinningData>(target_unready)
        .unwrap()
        .matrices
        .is_empty());
    assert_eq!(
        world
            .get_component::<MorphWeights>(target_disabled)
            .unwrap()
            .weights,
        vec![("Frozen".to_string(), 0.6)]
    );
    assert_eq!(
        world
            .get_component::<SkinningData>(target_disabled)
            .unwrap()
            .matrices,
        vec![Mat4::from_translation(Vec3::NEG_Z)]
    );
    assert_eq!(
        world
            .get_component::<MorphWeights>(target_manual)
            .unwrap()
            .weights,
        vec![("Manual".to_string(), 0.4)]
    );
    assert_eq!(
        world
            .get_component::<SkinningData>(target_manual)
            .unwrap()
            .matrices,
        vec![Mat4::from_translation(Vec3::Z)]
    );
}

#[test]
fn skinning_matrices_are_rebased_out_of_animated_mesh_ancestor_space() {
    let mut world = World::new();
    world.register_component::<PoseOutput>("PoseOutput");
    world.register_component::<Animator3D>("Animator3D");
    world.register_component::<SkeletonRef>("SkeletonRef");
    world.register_component::<SkinRef>("SkinRef");
    world.register_component::<TransformAnimationTarget3D>("TransformAnimationTarget3D");
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.register_component::<Parent>("Parent");
    world.register_component::<MorphWeights>("MorphWeights");
    world.register_component::<MorphTargetRef>("MorphTargetRef");
    world.register_component::<SkinningData>("SkinningData");
    world.insert_resource(AnimationControllerOutputCache::default());

    let controller = world.spawn();
    world.add_component(
        controller,
        SkeletonRef {
            skeleton: loaded_handle(AssetId::new(), make_test_skeleton(1)),
        },
    );
    world.add_component(
        controller,
        Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default()),
    );
    world.add_component(
        controller,
        PoseOutput {
            local_transforms: vec![BoneTransform {
                translation: Vec3::new(4.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            }],
        },
    );
    let controller_skin_matrix = Mat4::from_translation(Vec3::new(4.0, 2.0, 0.0));
    world.add_component(
        controller,
        SkinningData {
            matrices: vec![controller_skin_matrix],
        },
    );

    let animated_ancestor = world.spawn();
    world.add_component(animated_ancestor, Parent(controller));
    world.add_component(
        animated_ancestor,
        TransformAnimationTarget3D {
            bone_index: 0,
            import_scale: 2.0,
        },
    );
    world.add_component(animated_ancestor, LocalTransform3D::identity());

    let mesh = world.spawn();
    world.add_component(mesh, Parent(animated_ancestor));
    world.add_component(
        mesh,
        LocalTransform3D {
            position: Vec3::new(0.0, 0.0, 3.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(
        mesh,
        SkinningData {
            matrices: Vec::new(),
        },
    );
    world.add_component(
        mesh,
        SkinRef {
            skin: Handle::new(AssetId::NIL),
        },
    );

    let mut collect = collect_animation_controller_outputs.into_system();
    collect.initialize(&mut world);
    collect.run(&mut world);

    let mut apply = apply_transform_animation_targets.into_system();
    apply.initialize(&mut world);
    apply.run(&mut world);

    let ancestor_model = local_transform_to_mat4(
        *world
            .get_component::<LocalTransform3D>(animated_ancestor)
            .unwrap(),
    );
    let mesh_local =
        local_transform_to_mat4(*world.get_component::<LocalTransform3D>(mesh).unwrap());
    let copied_skin_matrix = world.get_component::<SkinningData>(mesh).unwrap().matrices[0];
    let draw_result = ancestor_model * mesh_local * copied_skin_matrix;

    assert_mat4_approx_eq(
        draw_result,
        Mat4::from_scale(Vec3::splat(2.0)) * controller_skin_matrix,
    );
    assert!(
        (draw_result.transform_point3(Vec3::ZERO)
            - (ancestor_model * mesh_local * controller_skin_matrix).transform_point3(Vec3::ZERO))
        .length()
            > 1.0,
        "regression setup must distinguish rebased skinning from the double-applied result"
    );
}

#[test]
fn scoped_morph_weights_do_not_cross_animate_same_named_mesh_targets() {
    let controller_weights = vec![
        (scoped_morph_target_name(3, "Smile"), 0.25),
        (scoped_morph_target_name(7, "Smile"), 0.75),
        ("Global".to_string(), 0.5),
    ];

    assert_eq!(
        morph_weights_for_target(&controller_weights, Some(3)),
        vec![("Smile".to_string(), 0.25), ("Global".to_string(), 0.5)]
    );
    assert_eq!(
        morph_weights_for_target(&controller_weights, Some(7)),
        vec![("Smile".to_string(), 0.75), ("Global".to_string(), 0.5)]
    );
}

#[test]
fn test_update_socket_attachments_writes_bone_global_transform() {
    let mut world = World::new();
    world.register_component::<SkeletonRef>("SkeletonRef");
    world.register_component::<PoseOutput>("PoseOutput");
    world.register_component::<SocketAttachment>("SocketAttachment");
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<Parent>("Parent");
    world.insert_resource(SocketAttachmentCache::default());

    let skeleton_id = AssetId::new();
    let skeleton = make_test_skeleton(2);
    let skeleton_entity = world.spawn();
    world.add_component(
        skeleton_entity,
        SkeletonRef {
            skeleton: loaded_handle(skeleton_id, skeleton.clone()),
        },
    );
    world.add_component(
        skeleton_entity,
        PoseOutput {
            local_transforms: vec![
                BoneTransform {
                    translation: Vec3::new(1.0, 0.0, 0.0),
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                },
                BoneTransform {
                    translation: Vec3::new(0.0, 2.0, 0.0),
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                },
            ],
        },
    );
    world.add_component(
        skeleton_entity,
        LocalTransform3D {
            position: Vec3::new(12.0, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(
        skeleton_entity,
        GlobalTransform3D {
            position: Vec3::new(10.0, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );

    let socket_entity = world.spawn();
    world.add_component(
        socket_entity,
        SocketAttachment {
            skeleton_entity,
            bone_index: 1,
            local_offset: BoneTransform {
                translation: Vec3::new(0.0, 0.0, 3.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        },
    );
    world.add_component(socket_entity, GlobalTransform3D::identity());

    let child_entity = world.spawn();
    world.add_component(
        child_entity,
        LocalTransform3D {
            position: Vec3::new(0.0, 0.0, 4.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(child_entity, GlobalTransform3D::identity());
    world.add_component(child_entity, Parent(socket_entity));

    let mut collect_sources = collect_socket_attachment_sources.into_system();
    collect_sources.initialize(&mut world);
    collect_sources.run(&mut world);

    let mut update_sockets = update_socket_attachments.into_system();
    update_sockets.initialize(&mut world);
    update_sockets.run(&mut world);

    let mut propagate = animation_transform_propagate.into_system();
    propagate.initialize(&mut world);
    propagate.run(&mut world);

    let global = world
        .get_component::<GlobalTransform3D>(socket_entity)
        .expect("socket global transform should be written");
    assert!((global.position.x - 13.0).abs() < 1e-5);
    assert!((global.position.y - 2.0).abs() < 1e-5);
    assert!((global.position.z - 3.0).abs() < 1e-5);

    let child_global = world
        .get_component::<GlobalTransform3D>(child_entity)
        .expect("socket child global transform should be propagated");
    assert!((child_global.position.x - 13.0).abs() < 1e-5);
    assert!((child_global.position.y - 2.0).abs() < 1e-5);
    assert!((child_global.position.z - 7.0).abs() < 1e-5);
}

#[test]
fn test_update_socket_attachments_resolves_chained_socket_sources() {
    let mut world = World::new();
    world.register_component::<SkeletonRef>("SkeletonRef");
    world.register_component::<PoseOutput>("PoseOutput");
    world.register_component::<SocketAttachment>("SocketAttachment");
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<Parent>("Parent");
    world.insert_resource(SocketAttachmentCache::default());

    let character_skeleton = make_test_skeleton(1);
    let character = world.spawn();
    world.add_component(
        character,
        SkeletonRef {
            skeleton: loaded_handle(AssetId::new(), character_skeleton.clone()),
        },
    );
    world.add_component(
        character,
        PoseOutput {
            local_transforms: vec![BoneTransform {
                translation: Vec3::new(1.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            }],
        },
    );
    world.add_component(
        character,
        LocalTransform3D {
            position: Vec3::new(10.0, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(character, GlobalTransform3D::identity());

    let weapon_skeleton = make_test_skeleton(1);
    let weapon = world.spawn();
    world.add_component(
        weapon,
        SkeletonRef {
            skeleton: loaded_handle(AssetId::new(), weapon_skeleton.clone()),
        },
    );
    world.add_component(
        weapon,
        PoseOutput {
            local_transforms: vec![BoneTransform {
                translation: Vec3::new(0.0, 2.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            }],
        },
    );
    world.add_component(
        weapon,
        SocketAttachment {
            skeleton_entity: character,
            bone_index: 0,
            local_offset: BoneTransform {
                translation: Vec3::new(0.0, 0.0, 3.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        },
    );
    world.add_component(weapon, GlobalTransform3D::identity());

    let muzzle = world.spawn();
    world.add_component(
        muzzle,
        SocketAttachment {
            skeleton_entity: weapon,
            bone_index: 0,
            local_offset: BoneTransform {
                translation: Vec3::new(0.0, 0.0, 4.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        },
    );
    world.add_component(muzzle, GlobalTransform3D::identity());

    let mut collect_sources = collect_socket_attachment_sources.into_system();
    collect_sources.initialize(&mut world);
    collect_sources.run(&mut world);

    let mut update_sockets = update_socket_attachments.into_system();
    update_sockets.initialize(&mut world);
    update_sockets.run(&mut world);

    let weapon_global = world
        .get_component::<GlobalTransform3D>(weapon)
        .expect("weapon socket global should be written");
    assert!((weapon_global.position.x - 11.0).abs() < 1e-5);
    assert!(weapon_global.position.y.abs() < 1e-5);
    assert!((weapon_global.position.z - 3.0).abs() < 1e-5);

    let muzzle_global = world
        .get_component::<GlobalTransform3D>(muzzle)
        .expect("muzzle socket global should be written");
    assert!((muzzle_global.position.x - 11.0).abs() < 1e-5);
    assert!((muzzle_global.position.y - 2.0).abs() < 1e-5);
    assert!((muzzle_global.position.z - 7.0).abs() < 1e-5);
}

#[test]
fn test_evaluate_single_entity_blend_space_1d_samples_and_blends() {
    let skeleton = make_test_skeleton(1);
    let slow_id = AssetId::new();
    let fast_id = AssetId::new();
    let slow = make_translation_clip(slow_id, 0.0);
    let fast = make_translation_clip(fast_id, 10.0);
    let server = server_with_clips(&[slow, fast]);

    let mut layout = ParameterLayout::default();
    layout.float_names.insert("speed".into(), 0);
    let graph = CompiledAnimationGraph {
        nodes: vec![
            GraphNode::BlendSpace1D {
                entries: vec![
                    crate::graph::node::BlendEntry1D {
                        position: 0.0,
                        clip_id: slow_id,
                        cursor_offset: 0,
                    },
                    crate::graph::node::BlendEntry1D {
                        position: 1.0,
                        clip_id: fast_id,
                        cursor_offset: 4,
                    },
                ],
                param: 0,
                sync: None,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: layout.clone(),
        clip_references: vec![slow_id, fast_id],
        max_concurrent_poses: 1,
        state_size: 8,
        state_metadata: Vec::new(),
    };

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
    assert!(animator.set_float(&layout, "speed", 0.5));
    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };

    evaluate_single_entity(
        &skeleton,
        &graph,
        &mut animator,
        &mut pose_output,
        &mut skinning,
        AnimationEvalOptions {
            dt: 0.5,
            asset_server: Some(&server),
        },
        Entity::new(0, 1),
    );

    assert!((pose_output.local_transforms[0].translation.x - 2.5).abs() < 1e-5);
    assert!(
        (f32::from_le_bytes(animator.graph_instance.state[0..4].try_into().unwrap()) - 0.5).abs()
            < 1e-6
    );
    assert!(
        (f32::from_le_bytes(animator.graph_instance.state[4..8].try_into().unwrap()) - 0.5).abs()
            < 1e-6
    );
}

#[test]
fn test_evaluate_single_entity_blend_space_1d_exact_match_samples_one_entry() {
    let skeleton = make_test_skeleton(1);
    let slow_id = AssetId::new();
    let mid_id = AssetId::new();
    let fast_id = AssetId::new();
    let slow = make_translation_clip(slow_id, 0.0);
    let mid = make_translation_clip(mid_id, 10.0);
    let fast = make_translation_clip(fast_id, 20.0);
    let server = server_with_clips(&[slow, mid, fast]);

    let mut layout = ParameterLayout::default();
    layout.float_names.insert("speed".into(), 0);
    let graph = CompiledAnimationGraph {
        nodes: vec![
            GraphNode::BlendSpace1D {
                entries: vec![
                    crate::graph::node::BlendEntry1D {
                        position: 0.0,
                        clip_id: slow_id,
                        cursor_offset: 0,
                    },
                    crate::graph::node::BlendEntry1D {
                        position: 1.0,
                        clip_id: mid_id,
                        cursor_offset: 4,
                    },
                    crate::graph::node::BlendEntry1D {
                        position: 2.0,
                        clip_id: fast_id,
                        cursor_offset: 8,
                    },
                ],
                param: 0,
                sync: None,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: layout.clone(),
        clip_references: vec![slow_id, mid_id, fast_id],
        max_concurrent_poses: 1,
        state_size: 12,
        state_metadata: Vec::new(),
    };

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
    assert!(animator.set_float(&layout, "speed", 1.0));
    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };

    evaluate_single_entity(
        &skeleton,
        &graph,
        &mut animator,
        &mut pose_output,
        &mut skinning,
        AnimationEvalOptions {
            dt: 0.5,
            asset_server: Some(&server),
        },
        Entity::new(0, 1),
    );

    assert!((pose_output.local_transforms[0].translation.x - 5.0).abs() < 1e-5);
    assert_eq!(
        f32::from_le_bytes(animator.graph_instance.state[0..4].try_into().unwrap()),
        0.0
    );
    assert!(
        (f32::from_le_bytes(animator.graph_instance.state[4..8].try_into().unwrap()) - 0.5).abs()
            < 1e-6
    );
    assert_eq!(
        f32::from_le_bytes(animator.graph_instance.state[8..12].try_into().unwrap()),
        0.0
    );
}

#[test]
fn test_evaluate_single_entity_blend_space_2d_samples_and_blends() {
    let skeleton = make_test_skeleton(1);
    let left_id = AssetId::new();
    let right_id = AssetId::new();
    let left = make_translation_clip(left_id, 0.0);
    let right = make_translation_clip(right_id, 10.0);
    let server = server_with_clips(&[left, right]);

    let mut layout = ParameterLayout::default();
    layout.float_names.insert("x".into(), 0);
    layout.float_names.insert("y".into(), 1);
    let graph = CompiledAnimationGraph {
        nodes: vec![
            GraphNode::BlendSpace2D {
                entries: vec![
                    crate::graph::node::BlendEntry2D {
                        position: [0.0, 0.0],
                        clip_id: left_id,
                        cursor_offset: 0,
                    },
                    crate::graph::node::BlendEntry2D {
                        position: [1.0, 0.0],
                        clip_id: right_id,
                        cursor_offset: 4,
                    },
                ],
                param_x: 0,
                param_y: 1,
                sync: None,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: layout.clone(),
        clip_references: vec![left_id, right_id],
        max_concurrent_poses: 1,
        state_size: 8,
        state_metadata: Vec::new(),
    };

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
    assert!(animator.set_float(&layout, "x", 0.5));
    assert!(animator.set_float(&layout, "y", 0.0));
    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };

    evaluate_single_entity(
        &skeleton,
        &graph,
        &mut animator,
        &mut pose_output,
        &mut skinning,
        AnimationEvalOptions {
            dt: 0.5,
            asset_server: Some(&server),
        },
        Entity::new(0, 1),
    );

    assert!((pose_output.local_transforms[0].translation.x - 2.5).abs() < 1e-5);
    assert!(
        (f32::from_le_bytes(animator.graph_instance.state[0..4].try_into().unwrap()) - 0.5).abs()
            < 1e-6
    );
    assert!(
        (f32::from_le_bytes(animator.graph_instance.state[4..8].try_into().unwrap()) - 0.5).abs()
            < 1e-6
    );
}

#[test]
fn test_evaluate_single_entity_blend_space_2d_missing_clip_advances_cursor_and_uses_rest_pose() {
    let skeleton = make_test_skeleton(1);
    let missing_id = AssetId::new();
    let loaded_id = AssetId::new();
    let loaded = make_translation_clip(loaded_id, 10.0);
    let server = server_with_clips(&[loaded]);

    let mut layout = ParameterLayout::default();
    layout.float_names.insert("x".into(), 0);
    layout.float_names.insert("y".into(), 1);
    let graph = CompiledAnimationGraph {
        nodes: vec![
            GraphNode::BlendSpace2D {
                entries: vec![
                    crate::graph::node::BlendEntry2D {
                        position: [0.0, 0.0],
                        clip_id: missing_id,
                        cursor_offset: 0,
                    },
                    crate::graph::node::BlendEntry2D {
                        position: [1.0, 0.0],
                        clip_id: loaded_id,
                        cursor_offset: 4,
                    },
                ],
                param_x: 0,
                param_y: 1,
                sync: None,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: layout.clone(),
        clip_references: vec![missing_id, loaded_id],
        max_concurrent_poses: 1,
        state_size: 8,
        state_metadata: Vec::new(),
    };

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
    assert!(animator.set_float(&layout, "x", 0.5));
    assert!(animator.set_float(&layout, "y", 0.0));
    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };

    evaluate_single_entity(
        &skeleton,
        &graph,
        &mut animator,
        &mut pose_output,
        &mut skinning,
        AnimationEvalOptions {
            dt: 0.5,
            asset_server: Some(&server),
        },
        Entity::new(0, 1),
    );

    assert!((pose_output.local_transforms[0].translation.x - 2.5).abs() < 1e-5);
    assert!(
        (f32::from_le_bytes(animator.graph_instance.state[0..4].try_into().unwrap()) - 0.5).abs()
            < 1e-6
    );
    assert!(
        (f32::from_le_bytes(animator.graph_instance.state[4..8].try_into().unwrap()) - 0.5).abs()
            < 1e-6
    );
}

#[test]
fn test_evaluate_single_entity_blend_space_2d_exact_match_samples_one_entry() {
    let skeleton = make_test_skeleton(1);
    let left_id = AssetId::new();
    let right_id = AssetId::new();
    let left = make_translation_clip(left_id, 0.0);
    let right = make_translation_clip(right_id, 10.0);
    let server = server_with_clips(&[left, right]);

    let mut layout = ParameterLayout::default();
    layout.float_names.insert("x".into(), 0);
    layout.float_names.insert("y".into(), 1);
    let graph = CompiledAnimationGraph {
        nodes: vec![
            GraphNode::BlendSpace2D {
                entries: vec![
                    crate::graph::node::BlendEntry2D {
                        position: [0.0, 0.0],
                        clip_id: left_id,
                        cursor_offset: 0,
                    },
                    crate::graph::node::BlendEntry2D {
                        position: [1.0, 0.0],
                        clip_id: right_id,
                        cursor_offset: 4,
                    },
                ],
                param_x: 0,
                param_y: 1,
                sync: None,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: layout.clone(),
        clip_references: vec![left_id, right_id],
        max_concurrent_poses: 1,
        state_size: 8,
        state_metadata: Vec::new(),
    };

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
    assert!(animator.set_float(&layout, "x", 1.0));
    assert!(animator.set_float(&layout, "y", 0.0));
    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };

    evaluate_single_entity(
        &skeleton,
        &graph,
        &mut animator,
        &mut pose_output,
        &mut skinning,
        AnimationEvalOptions {
            dt: 0.5,
            asset_server: Some(&server),
        },
        Entity::new(0, 1),
    );

    assert!((pose_output.local_transforms[0].translation.x - 5.0).abs() < 1e-5);
    assert_eq!(
        f32::from_le_bytes(animator.graph_instance.state[0..4].try_into().unwrap()),
        0.0
    );
    assert!(
        (f32::from_le_bytes(animator.graph_instance.state[4..8].try_into().unwrap()) - 0.5).abs()
            < 1e-6
    );
}

#[test]
fn test_evaluate_single_entity_blend_space_2d_weights_three_entries() {
    let skeleton = make_test_skeleton(1);
    let a_id = AssetId::new();
    let b_id = AssetId::new();
    let c_id = AssetId::new();
    let a = make_translation_clip(a_id, 0.0);
    let b = make_translation_clip(b_id, 10.0);
    let c = make_translation_clip(c_id, 20.0);
    let server = server_with_clips(&[a, b, c]);

    let mut layout = ParameterLayout::default();
    layout.float_names.insert("x".into(), 0);
    layout.float_names.insert("y".into(), 1);
    let graph = CompiledAnimationGraph {
        nodes: vec![
            GraphNode::BlendSpace2D {
                entries: vec![
                    crate::graph::node::BlendEntry2D {
                        position: [-1.0, 0.0],
                        clip_id: a_id,
                        cursor_offset: 0,
                    },
                    crate::graph::node::BlendEntry2D {
                        position: [1.0, 0.0],
                        clip_id: b_id,
                        cursor_offset: 4,
                    },
                    crate::graph::node::BlendEntry2D {
                        position: [0.0, 1.0],
                        clip_id: c_id,
                        cursor_offset: 8,
                    },
                ],
                param_x: 0,
                param_y: 1,
                sync: None,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: layout.clone(),
        clip_references: vec![a_id, b_id, c_id],
        max_concurrent_poses: 1,
        state_size: 12,
        state_metadata: Vec::new(),
    };

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
    assert!(animator.set_float(&layout, "x", 0.0));
    assert!(animator.set_float(&layout, "y", 0.0));
    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };

    evaluate_single_entity(
        &skeleton,
        &graph,
        &mut animator,
        &mut pose_output,
        &mut skinning,
        AnimationEvalOptions {
            dt: 0.5,
            asset_server: Some(&server),
        },
        Entity::new(0, 1),
    );

    assert!((pose_output.local_transforms[0].translation.x - 5.0).abs() < 1e-5);
}

#[test]
fn test_evaluate_single_entity_blend_space_2d_far_parameters_still_normalize_weights() {
    let skeleton = make_test_skeleton(1);
    let left_id = AssetId::new();
    let right_id = AssetId::new();
    let left = make_translation_clip(left_id, 0.0);
    let right = make_translation_clip(right_id, 10.0);
    let server = server_with_clips(&[left, right]);

    let mut layout = ParameterLayout::default();
    layout.float_names.insert("x".into(), 0);
    layout.float_names.insert("y".into(), 1);
    let graph = CompiledAnimationGraph {
        nodes: vec![
            GraphNode::BlendSpace2D {
                entries: vec![
                    crate::graph::node::BlendEntry2D {
                        position: [0.0, 0.0],
                        clip_id: left_id,
                        cursor_offset: 0,
                    },
                    crate::graph::node::BlendEntry2D {
                        position: [1.0, 0.0],
                        clip_id: right_id,
                        cursor_offset: 4,
                    },
                ],
                param_x: 0,
                param_y: 1,
                sync: None,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: layout.clone(),
        clip_references: vec![left_id, right_id],
        max_concurrent_poses: 1,
        state_size: 8,
        state_metadata: Vec::new(),
    };

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
    assert!(animator.set_float(&layout, "x", 10_000.0));
    assert!(animator.set_float(&layout, "y", 0.0));
    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };

    evaluate_single_entity(
        &skeleton,
        &graph,
        &mut animator,
        &mut pose_output,
        &mut skinning,
        AnimationEvalOptions {
            dt: 0.5,
            asset_server: Some(&server),
        },
        Entity::new(0, 1),
    );

    let left_weight = 1.0 / (10_000.0_f32 * 10_000.0);
    let right_distance = 9_999.0_f32;
    let right_weight = 1.0 / (right_distance * right_distance);
    let expected = 5.0 * right_weight / (left_weight + right_weight);
    assert!((pose_output.local_transforms[0].translation.x - expected).abs() < 1e-5);
}

#[test]
fn test_evaluate_single_entity_blend_space_1d_missing_clip_advances_cursor_and_uses_rest_pose() {
    let skeleton = make_test_skeleton(1);
    let missing_id = AssetId::new();
    let loaded_id = AssetId::new();
    let loaded = make_translation_clip(loaded_id, 10.0);
    let server = server_with_clips(&[loaded]);

    let mut layout = ParameterLayout::default();
    layout.float_names.insert("speed".into(), 0);
    let graph = CompiledAnimationGraph {
        nodes: vec![
            GraphNode::BlendSpace1D {
                entries: vec![
                    crate::graph::node::BlendEntry1D {
                        position: 0.0,
                        clip_id: missing_id,
                        cursor_offset: 0,
                    },
                    crate::graph::node::BlendEntry1D {
                        position: 1.0,
                        clip_id: loaded_id,
                        cursor_offset: 4,
                    },
                ],
                param: 0,
                sync: None,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: layout.clone(),
        clip_references: vec![missing_id, loaded_id],
        max_concurrent_poses: 1,
        state_size: 8,
        state_metadata: Vec::new(),
    };

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
    assert!(animator.set_float(&layout, "speed", 0.5));
    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };

    evaluate_single_entity(
        &skeleton,
        &graph,
        &mut animator,
        &mut pose_output,
        &mut skinning,
        AnimationEvalOptions {
            dt: 0.5,
            asset_server: Some(&server),
        },
        Entity::new(0, 1),
    );

    assert!((pose_output.local_transforms[0].translation.x - 2.5).abs() < 1e-5);
    assert!(
        (f32::from_le_bytes(animator.graph_instance.state[0..4].try_into().unwrap()) - 0.5).abs()
            < 1e-6
    );
    assert!(
        (f32::from_le_bytes(animator.graph_instance.state[4..8].try_into().unwrap()) - 0.5).abs()
            < 1e-6
    );
}

#[test]
fn test_evaluate_single_entity_blend_space_1d_sync_samples_and_advances_cursors() {
    let skeleton = make_test_skeleton(1);
    let slow_id = AssetId::new();
    let fast_id = AssetId::new();
    let slow = make_translation_clip(slow_id, 0.0);
    let fast = make_translation_clip(fast_id, 10.0);
    let server = server_with_clips(&[slow, fast]);

    let mut layout = ParameterLayout::default();
    layout.float_names.insert("speed".into(), 0);
    let graph = CompiledAnimationGraph {
        nodes: vec![
            GraphNode::BlendSpace1D {
                entries: vec![
                    crate::graph::node::BlendEntry1D {
                        position: 0.0,
                        clip_id: slow_id,
                        cursor_offset: 0,
                    },
                    crate::graph::node::BlendEntry1D {
                        position: 1.0,
                        clip_id: fast_id,
                        cursor_offset: 4,
                    },
                ],
                param: 0,
                sync: Some(SyncGroupConfig {
                    group_name: "locomotion".into(),
                    marker_based: false,
                }),
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: layout.clone(),
        clip_references: vec![slow_id, fast_id],
        max_concurrent_poses: 1,
        state_size: 8,
        state_metadata: Vec::new(),
    };

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
    assert!(animator.set_float(&layout, "speed", 0.5));
    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };

    evaluate_single_entity(
        &skeleton,
        &graph,
        &mut animator,
        &mut pose_output,
        &mut skinning,
        AnimationEvalOptions {
            dt: 0.5,
            asset_server: Some(&server),
        },
        Entity::new(0, 1),
    );

    assert!(
        (pose_output.local_transforms[0].translation.x - 2.5).abs() < 1e-5,
        "expected synced blend pose to sample both clips"
    );
    assert!(
        (f32::from_le_bytes(animator.graph_instance.state[0..4].try_into().unwrap()) - 0.5).abs()
            < 1e-6
    );
    assert!(
        (f32::from_le_bytes(animator.graph_instance.state[4..8].try_into().unwrap()) - 0.5).abs()
            < 1e-6
    );
}

#[test]
fn test_evaluate_single_entity_blend_space_2d_sync_samples_and_advances_cursors() {
    let skeleton = make_test_skeleton(1);
    let left_id = AssetId::new();
    let right_id = AssetId::new();
    let left = make_translation_clip(left_id, 0.0);
    let right = make_translation_clip(right_id, 10.0);
    let server = server_with_clips(&[left, right]);

    let mut layout = ParameterLayout::default();
    layout.float_names.insert("x".into(), 0);
    layout.float_names.insert("y".into(), 1);
    let graph = CompiledAnimationGraph {
        nodes: vec![
            GraphNode::BlendSpace2D {
                entries: vec![
                    crate::graph::node::BlendEntry2D {
                        position: [0.0, 0.0],
                        clip_id: left_id,
                        cursor_offset: 0,
                    },
                    crate::graph::node::BlendEntry2D {
                        position: [1.0, 0.0],
                        clip_id: right_id,
                        cursor_offset: 4,
                    },
                ],
                param_x: 0,
                param_y: 1,
                sync: Some(SyncGroupConfig {
                    group_name: "locomotion".into(),
                    marker_based: true,
                }),
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: layout.clone(),
        clip_references: vec![left_id, right_id],
        max_concurrent_poses: 1,
        state_size: 8,
        state_metadata: Vec::new(),
    };

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
    assert!(animator.set_float(&layout, "x", 0.5));
    assert!(animator.set_float(&layout, "y", 0.0));
    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };

    evaluate_single_entity(
        &skeleton,
        &graph,
        &mut animator,
        &mut pose_output,
        &mut skinning,
        AnimationEvalOptions {
            dt: 0.5,
            asset_server: Some(&server),
        },
        Entity::new(0, 1),
    );

    assert!(
        (pose_output.local_transforms[0].translation.x - 2.5).abs() < 1e-5,
        "expected synced blend pose to sample both clips"
    );
    assert!(
        (f32::from_le_bytes(animator.graph_instance.state[0..4].try_into().unwrap()) - 0.5).abs()
            < 1e-6
    );
    assert!(
        (f32::from_le_bytes(animator.graph_instance.state[4..8].try_into().unwrap()) - 0.5).abs()
            < 1e-6
    );
}

#[test]
fn test_evaluate_single_entity_autoloads_catalog_clip() {
    let skeleton = make_test_skeleton(2);
    let clip_id = AssetId::new();
    let clip = make_translation_clip(clip_id, 8.0);
    let graph = CompiledAnimationGraph {
        nodes: vec![
            GraphNode::SampleClip {
                clip_id,
                cursor_offset: 0,
                speed_param: None,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: ParameterLayout::default(),
        clip_references: vec![clip_id],
        max_concurrent_poses: 1,
        state_size: 4,
        state_metadata: Vec::new(),
    };
    let catalog = TomlCatalog::from_toml(&format!(
        r#"
[[groups]]
id = 1
file = "animations.bin"
compression = "none"

[[entries]]
asset_id = "{clip_id}"
type_name = "AnimationClip3D"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["clips/walk.acaciadata"]
"#
    ))
    .unwrap();
    let mut provider = MemoryProvider::new();
    provider.insert(clip_id, bincode::serialize(&clip).expect("serialize clip"));
    let mut server = AssetServer::new();
    server.register_loader(AnimationClip3DLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &graph.parameter_layout);
    let mut pose_output = PoseOutput::new(2);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };
    let entity = Entity::new(0, 1);

    evaluate_single_entity(
        &skeleton,
        &graph,
        &mut animator,
        &mut pose_output,
        &mut skinning,
        AnimationEvalOptions {
            dt: 0.5,
            asset_server: Some(&server),
        },
        entity,
    );
    assert_eq!(pose_output.local_transforms, skeleton.rest_pose);

    let handle = server
        .get_handle::<AnimationClip3D>(clip_id)
        .expect("catalog clip should create an AssetServer handle");
    let start = std::time::Instant::now();
    while handle.state() != HandleState::Loaded {
        if handle.state() == HandleState::Failed {
            panic!("catalog clip load failed: {:?}", handle.error().as_deref());
        }
        assert!(
            start.elapsed() <= std::time::Duration::from_secs(5),
            "catalog clip load timed out"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    evaluate_single_entity(
        &skeleton,
        &graph,
        &mut animator,
        &mut pose_output,
        &mut skinning,
        AnimationEvalOptions {
            dt: 0.5,
            asset_server: Some(&server),
        },
        entity,
    );

    assert!((pose_output.local_transforms[0].translation.x - 8.0).abs() < 1e-5);
    assert_eq!(pose_output.local_transforms[1], skeleton.rest_pose[1]);
}

#[test]
fn test_evaluate_single_entity_skinning_matrices() {
    let skeleton = make_test_skeleton(2);
    let graph = make_simple_graph();
    let layout = &graph.parameter_layout;

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, layout);
    let mut pose_output = PoseOutput::new(2);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };
    let entity = Entity::new(1, 1);

    evaluate_single_entity(
        &skeleton,
        &graph,
        &mut animator,
        &mut pose_output,
        &mut skinning,
        AnimationEvalOptions {
            dt: 1.0 / 60.0,
            asset_server: None,
        },
        entity,
    );

    // With identity inverse bind matrices, skinning matrices should equal
    // the model-space transforms computed from the local pose chain.
    assert_eq!(skinning.matrices.len(), 2);

    // Root bone: model-space == local-space.
    let root_expected = pose_output.local_transforms[0].to_mat4();
    let root_diff = (skinning.matrices[0] - root_expected).abs_diff_eq(Mat4::ZERO, 1e-5);
    assert!(root_diff, "root skinning matrix mismatch");

    // Child bone: model-space == parent * local.
    let child_expected =
        pose_output.local_transforms[0].to_mat4() * pose_output.local_transforms[1].to_mat4();
    let child_diff = (skinning.matrices[1] - child_expected).abs_diff_eq(Mat4::ZERO, 1e-5);
    assert!(child_diff, "child skinning matrix mismatch");
}

#[test]
fn test_evaluate_single_entity_resets_triggers() {
    let skeleton = make_test_skeleton(1);
    let graph = make_simple_graph();

    let mut layout = ParameterLayout::default();
    layout.trigger_names.insert("jump".into(), 0);

    let graph_with_trigger = CompiledAnimationGraph {
        parameter_layout: layout.clone(),
        ..graph
    };

    let mut animator = Animator3D::new(AssetId::NIL, graph_with_trigger.state_size, &layout);
    animator.set_trigger(&layout, "jump");
    assert!(animator.parameters.trigger(0));

    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };
    let entity = Entity::new(0, 1);

    evaluate_single_entity(
        &skeleton,
        &graph_with_trigger,
        &mut animator,
        &mut pose_output,
        &mut skinning,
        AnimationEvalOptions {
            dt: 1.0 / 60.0,
            asset_server: None,
        },
        entity,
    );

    // Triggers should be reset after evaluation.
    assert!(
        !animator.parameters.trigger(0),
        "trigger should be reset after evaluation"
    );
}

#[test]
fn test_evaluate_single_entity_disabled_speed() {
    let skeleton = make_test_skeleton(1);
    let graph = make_simple_graph();
    let layout = &graph.parameter_layout;

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, layout);
    animator.speed = 2.0;

    let mut pose_output = PoseOutput::new(1);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };
    let entity = Entity::new(0, 1);

    // First evaluation at speed 2.0.
    evaluate_single_entity(
        &skeleton,
        &graph,
        &mut animator,
        &mut pose_output,
        &mut skinning,
        AnimationEvalOptions {
            dt: 1.0 / 60.0,
            asset_server: None,
        },
        entity,
    );

    // The cursor should have advanced by dt * speed (2.0 * 1/60).
    // The cursor is stored as an f32 at offset 0 in the graph instance state.
    let cursor_bytes: [u8; 4] = animator.graph_instance.state[0..4].try_into().unwrap();
    let cursor = f32::from_le_bytes(cursor_bytes);
    let expected = (1.0 / 60.0) * 2.0;
    assert!(
        (cursor - expected).abs() < 1e-6,
        "cursor should advance by dt*speed, got {cursor}, expected {expected}"
    );
}

#[test]
fn test_evaluate_single_entity_no_output_node() {
    let skeleton = make_test_skeleton(2);

    // Graph with no Output node.
    let graph = CompiledAnimationGraph {
        nodes: vec![GraphNode::SampleClip {
            clip_id: AssetId::NIL,
            cursor_offset: 0,
            speed_param: None,
            out: 0,
        }],
        parameter_layout: ParameterLayout::default(),
        clip_references: vec![],
        max_concurrent_poses: 4,
        state_size: 4,
        state_metadata: Vec::new(),
    };
    let layout = &graph.parameter_layout;

    let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, layout);
    let mut pose_output = PoseOutput::new(2);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };
    let entity = Entity::new(0, 1);

    evaluate_single_entity(
        &skeleton,
        &graph,
        &mut animator,
        &mut pose_output,
        &mut skinning,
        AnimationEvalOptions {
            dt: 1.0 / 60.0,
            asset_server: None,
        },
        entity,
    );

    // With no output node, should fall back to rest pose.
    for (i, bt) in pose_output.local_transforms.iter().enumerate() {
        assert_eq!(
            *bt, skeleton.rest_pose[i],
            "bone {i} should fall back to rest pose when no Output node"
        );
    }
    assert_eq!(skinning.matrices.len(), 2);
}

#[test]
fn test_animation_evaluate_resolves_loaded_graph_from_asset_server() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationPlugin);

    let graph_id = AssetId::new();
    let graph = make_simple_graph();
    {
        let server = app.world.resource_mut::<AssetServer>();
        server.register_loader(TestGraphLoader {
            graph: graph.clone(),
        });
        add_test_graph_catalog(server, graph_id);
        let handle = server.load_from_bytes::<CompiledAnimationGraph>(graph_id, b"graph");
        assert_eq!(handle.state(), HandleState::Loaded);
    }

    let skeleton = make_test_skeleton(3);
    let skeleton_id = AssetId::new();
    let skeleton_handle = loaded_handle(skeleton_id, skeleton.clone());
    let entity = app.world.spawn();
    app.world.insert(
        entity,
        SkeletonRef {
            skeleton: skeleton_handle,
        },
    );
    app.world.insert(
        entity,
        Animator3D::new(graph_id, 0, &ParameterLayout::default()),
    );
    app.world.insert(entity, PoseOutput::new(3));
    app.world.insert(
        entity,
        SkinningData {
            matrices: Vec::new(),
        },
    );

    app.run_once();

    let animator = app.world.get::<Animator3D>(entity).unwrap();
    assert_eq!(animator.graph_instance.graph_id(), graph_id);
    assert_eq!(
        animator.graph_instance.state.len(),
        graph.state_size as usize
    );
    assert_eq!(animator.parameter_layout, graph.parameter_layout);

    let pose_output = app.world.get::<PoseOutput>(entity).unwrap();
    assert_eq!(pose_output.local_transforms, skeleton.rest_pose);

    let skinning = app.world.get::<SkinningData>(entity).unwrap();
    assert_eq!(skinning.matrices.len(), 3);
}

#[test]
fn animation_evaluate_adopts_asset_server_skeleton_handle() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationPlugin);

    let skeleton = make_test_skeleton(2);
    let skeleton_id = AssetId::new();
    let bytes = bincode::serialize(&skeleton).unwrap();
    let loaded = app
        .world
        .resource_mut::<AssetServer>()
        .load_from_bytes::<Skeleton>(skeleton_id, &bytes);
    assert_eq!(loaded.state(), HandleState::Loaded);

    let entity = app.world.spawn();
    app.world.insert(
        entity,
        SkeletonRef {
            skeleton: Handle::new(skeleton_id),
        },
    );
    app.world.insert(
        entity,
        Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default()),
    );
    app.world.insert(entity, PoseOutput::new(2));
    app.world.insert(
        entity,
        SkinningData {
            matrices: Vec::new(),
        },
    );

    app.run_once();

    assert!(app
        .world
        .get::<SkeletonRef>(entity)
        .unwrap()
        .skeleton
        .get()
        .is_some());
    assert_eq!(
        app.world
            .get::<PoseOutput>(entity)
            .unwrap()
            .local_transforms,
        skeleton.rest_pose
    );
}

#[test]
fn animation_evaluate_clears_controller_outputs_when_skeleton_is_missing() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationPlugin);

    let missing_skeleton = Handle::<Skeleton>::new(AssetId::new());
    missing_skeleton.set_missing();
    let entity = app.world.spawn();
    app.world.insert(
        entity,
        SkeletonRef {
            skeleton: missing_skeleton,
        },
    );
    app.world.insert(
        entity,
        Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default()),
    );
    app.world.insert(entity, PoseOutput::new(1));
    app.world.insert(
        entity,
        SkinningData {
            matrices: vec![Mat4::from_translation(Vec3::X)],
        },
    );
    app.world.insert(
        entity,
        MorphWeights {
            weights: vec![("Stale".to_string(), 1.0)],
        },
    );

    app.run_once();

    assert!(app
        .world
        .get::<SkinningData>(entity)
        .unwrap()
        .matrices
        .is_empty());
    assert!(app
        .world
        .get::<MorphWeights>(entity)
        .unwrap()
        .weights
        .is_empty());
}

#[test]
fn test_animation_evaluate_samples_loaded_clip_asset() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationPlugin);

    let graph_id = AssetId::new();
    let clip_id = AssetId::new();
    let clip = make_translation_clip(clip_id, 4.0);
    let graph = CompiledAnimationGraph {
        nodes: vec![
            GraphNode::SampleClip {
                clip_id,
                cursor_offset: 0,
                speed_param: None,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: ParameterLayout::default(),
        clip_references: vec![clip_id],
        max_concurrent_poses: 1,
        state_size: 4,
        state_metadata: Vec::new(),
    };
    {
        let server = app.world.resource_mut::<AssetServer>();
        server.register_loader(TestGraphLoader {
            graph: graph.clone(),
        });
        add_test_graph_catalog(server, graph_id);
        let graph_handle = server.load_from_bytes::<CompiledAnimationGraph>(graph_id, b"graph");
        assert_eq!(graph_handle.state(), HandleState::Loaded);
        let clip_bytes = bincode::serialize(&clip).expect("serialize clip");
        let clip_handle = server.load_from_bytes::<AnimationClip3D>(clip_id, &clip_bytes);
        assert_eq!(clip_handle.state(), HandleState::Loaded);
    }

    let skeleton = make_test_skeleton(2);
    let skeleton_handle = loaded_handle(AssetId::new(), skeleton.clone());
    let entity = app.world.spawn();
    app.world.insert(
        entity,
        SkeletonRef {
            skeleton: skeleton_handle,
        },
    );
    app.world.insert(
        entity,
        Animator3D::new(graph_id, graph.state_size, &graph.parameter_layout),
    );
    app.world.insert(entity, PoseOutput::new(2));
    app.world.insert(
        entity,
        SkinningData {
            matrices: Vec::new(),
        },
    );

    app.run_once();

    let pose_output = app.world.get::<PoseOutput>(entity).unwrap();
    assert!(pose_output.local_transforms[0].translation.x > 0.0);
    assert_eq!(pose_output.local_transforms[1], skeleton.rest_pose[1]);
}

#[test]
fn test_animation_evaluate_autoloads_catalog_graph() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationPlugin);

    let graph_id = AssetId::new();
    let graph = make_simple_graph();
    let catalog = TomlCatalog::from_toml(&format!(
        r#"
[[groups]]
id = 1
file = "animations.bin"
compression = "none"

[[entries]]
asset_id = "{graph_id}"
type_name = "CompiledAnimationGraph"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["graphs/simple.acag-test"]
"#
    ))
    .unwrap();
    let mut provider = MemoryProvider::new();
    provider.insert(graph_id, b"graph".to_vec());
    {
        let server = app.world.resource_mut::<AssetServer>();
        server.register_loader(TestGraphLoader {
            graph: graph.clone(),
        });
        server.add_catalog(catalog);
        server.add_provider(provider);
    }

    let skeleton = make_test_skeleton(2);
    let skeleton_handle = loaded_handle(AssetId::new(), skeleton.clone());
    let entity = app.world.spawn();
    app.world.insert(
        entity,
        SkeletonRef {
            skeleton: skeleton_handle,
        },
    );
    app.world.insert(
        entity,
        Animator3D::new(graph_id, 0, &ParameterLayout::default()),
    );
    app.world.insert(entity, PoseOutput::new(2));
    app.world.insert(
        entity,
        SkinningData {
            matrices: Vec::new(),
        },
    );

    app.run_once();

    let handle = {
        let server = app.world.resource::<AssetServer>();
        server
            .get_handle::<CompiledAnimationGraph>(graph_id)
            .expect("catalog graph should create an AssetServer handle")
    };
    let start = std::time::Instant::now();
    while handle.state() != HandleState::Loaded {
        if handle.state() == HandleState::Failed {
            panic!("catalog graph load failed: {:?}", handle.error().as_deref());
        }
        assert!(
            start.elapsed() <= std::time::Duration::from_secs(5),
            "catalog graph load timed out"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    app.update();

    let animator = app.world.get::<Animator3D>(entity).unwrap();
    assert_eq!(animator.graph_instance.graph_id(), graph_id);
    assert_eq!(
        animator.graph_instance.state.len(),
        graph.state_size as usize
    );

    let pose_output = app.world.get::<PoseOutput>(entity).unwrap();
    assert_eq!(pose_output.local_transforms, skeleton.rest_pose);
}

#[test]
fn test_animation_evaluate_uses_loaded_graph_handle_without_server_lookup() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationPlugin);

    let graph_id = AssetId::new();
    let graph = make_simple_graph();
    let graph_handle = loaded_handle(graph_id, graph.clone());
    let skeleton = make_test_skeleton(2);
    let skeleton_handle = loaded_handle(AssetId::new(), skeleton.clone());
    let entity = app.world.spawn();
    app.world.insert(
        entity,
        SkeletonRef {
            skeleton: skeleton_handle,
        },
    );
    app.world
        .insert(entity, Animator3D::from_graph_handle(graph_handle));
    app.world.insert(entity, PoseOutput::new(2));
    app.world.insert(
        entity,
        SkinningData {
            matrices: Vec::new(),
        },
    );

    app.run_once();

    let animator = app.world.get::<Animator3D>(entity).unwrap();
    assert_eq!(
        animator.graph_instance.state.len(),
        graph.state_size as usize
    );

    let pose_output = app.world.get::<PoseOutput>(entity).unwrap();
    assert_eq!(pose_output.local_transforms, skeleton.rest_pose);
}

#[test]
fn test_animation_evaluate_missing_graph_falls_back_without_failed_handle() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationPlugin);

    let graph_id = AssetId::new();
    let skeleton = make_test_skeleton(2);
    let skeleton_handle = loaded_handle(AssetId::new(), skeleton.clone());
    let entity = app.world.spawn();
    app.world.insert(
        entity,
        SkeletonRef {
            skeleton: skeleton_handle,
        },
    );
    app.world.insert(
        entity,
        Animator3D::new(graph_id, 0, &ParameterLayout::default()),
    );
    app.world.insert(entity, PoseOutput::new(2));
    app.world.insert(
        entity,
        SkinningData {
            matrices: Vec::new(),
        },
    );

    app.run_once();

    let pose_output = app.world.get::<PoseOutput>(entity).unwrap();
    assert_eq!(pose_output.local_transforms, skeleton.rest_pose);

    let server = app.world.resource::<AssetServer>();
    assert!(server
        .get_handle::<CompiledAnimationGraph>(graph_id)
        .is_none());
}

#[test]
fn missing_non_nil_graph_clears_stale_morph_weights_but_nil_graph_preserves_manual_weights() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationPlugin);

    let skeleton = make_test_skeleton(1);
    let missing_graph_id = AssetId::new();
    let missing_graph = Handle::<CompiledAnimationGraph>::new(missing_graph_id);
    missing_graph.set_missing();
    let missing_entity = app.world.spawn();
    app.world.insert(
        missing_entity,
        SkeletonRef {
            skeleton: loaded_handle(AssetId::new(), skeleton.clone()),
        },
    );
    let mut missing_animator = Animator3D::new(missing_graph_id, 0, &ParameterLayout::default());
    missing_animator.set_graph_handle(missing_graph);
    app.world.insert(missing_entity, missing_animator);
    app.world.insert(missing_entity, PoseOutput::new(1));
    app.world.insert(
        missing_entity,
        SkinningData {
            matrices: Vec::new(),
        },
    );
    app.world.insert(
        missing_entity,
        MorphWeights {
            weights: vec![("Stale".to_string(), 1.0)],
        },
    );

    let manual_entity = app.world.spawn();
    app.world.insert(
        manual_entity,
        SkeletonRef {
            skeleton: loaded_handle(AssetId::new(), skeleton),
        },
    );
    app.world.insert(
        manual_entity,
        Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default()),
    );
    app.world.insert(manual_entity, PoseOutput::new(1));
    app.world.insert(
        manual_entity,
        SkinningData {
            matrices: Vec::new(),
        },
    );
    app.world.insert(
        manual_entity,
        MorphWeights {
            weights: vec![("Manual".to_string(), 0.5)],
        },
    );

    app.run_once();

    assert!(app
        .world
        .get::<MorphWeights>(missing_entity)
        .unwrap()
        .weights
        .is_empty());
    assert_eq!(
        app.world
            .get::<MorphWeights>(manual_entity)
            .unwrap()
            .weights,
        vec![("Manual".to_string(), 0.5)]
    );
}

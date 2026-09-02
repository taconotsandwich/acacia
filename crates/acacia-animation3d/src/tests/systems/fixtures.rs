use super::*;
use crate::clip::{AnimationClip3D, AnimationClipLoader3D, BoneTrack, LoopMode, RootMotionTrack};
use crate::curve::{AnimationCurve, InterpolationMode, Keyframe};
use crate::graph::node::{AnimationGraph, GraphNode, MotionMatchConfig};
use crate::graph::parameter::ParameterLayout;
use crate::montage::{BlendCurve, BlendParams, MontageLoader, MontageSection};
use crate::morph::{
    scoped_morph_target_name, MorphTarget, MorphTargetData, MorphTrack, MorphWeights,
    ScriptedMorphWeights,
};
use crate::motion_matching::database::{
    MotionDatabase, MotionDatabaseLoader, PoseFeature, TrajectoryFeature,
};
use crate::plugin::AnimationPlugin3D;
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
    graph: AnimationGraph,
}

impl AssetLoader for TestGraphLoader {
    type Asset = AnimationGraph;

    fn load(
        &self,
        _bytes: &[u8],
        _ctx: &mut LoadContext,
    ) -> Result<AnimationGraph, AssetError> {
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

fn make_simple_graph() -> AnimationGraph {
    // A minimal graph: one SampleClip node feeding an Output node.
    AnimationGraph {
        skeleton_id: AssetId::NIL,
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
schema = 1

[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{graph_id}"
type_name = "acacia.animation3d.animationgraph"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["project://assets/graphs/test.acag-test"]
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
    server.register_loader(AnimationClipLoader3D);
    for clip in clips {
        let bytes = crate::asset_codec::encode(clip).expect("serialize clip");
        let handle = server.load_from_bytes::<AnimationClip3D>(clip.skeleton_id, &bytes);
        assert_eq!(handle.state(), HandleState::Loaded);
    }
    server
}

fn add_asset_catalog(server: &mut AssetServer, entries: &[(&str, AssetId, &str)]) {
    let mut catalog = String::from(
        r#"
schema = 1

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

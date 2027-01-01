use acacia_curve::{Curve, CurveInterpolation, CurveKey, Ease};
use crate::clip::{AnimationClip3DLoader, BoneTrack, RootMotionTrack};
use crate::graph::node::{DEFAULT_STEERING_HALF_LIFE, GraphNode, MotionMatchConfig};
use acacia_animation_core::ParameterLayout;
use crate::montage::{BlendParams, Montage3DLoader, MontageSection3D};
use crate::morph::{scoped_morph_target_name, MorphTarget, MorphTrack};
use crate::motion_matching::database::{MotionDatabase, MotionDatabaseLoader};
use crate::motion_matching::features::{FeatureWeights, MotionFeatureSchema};
use crate::plugin::AnimationPlugin3D;
use acacia_animation_core::SyncGroupConfig;
use acacia_animation_core::TagPayload;
use crate::test_assets::add_asset_catalog;
use acacia_app::{App, MinimalPlugins};
use acacia_core::{Asset, Quaternion, Resource, Vector3};
use acacia_ecs::{IntoSystem, System, World};
use acacia_loader::{
    AssetError, AssetLoader, Handle, LoadContext, MemoryProvider, TomlCatalog,
};
use glam::Quat;

#[derive(Clone)]
struct TestGraphLoader {
    graph: AnimationGraph3D,
}

impl AssetLoader for TestGraphLoader {
    type Asset = AnimationGraph3D;

    fn load(
        &self,
        _bytes: &[u8],
        _ctx: &mut LoadContext,
    ) -> Result<AnimationGraph3D, AssetError> {
        Ok(self.graph.clone())
    }

    fn extensions(&self) -> &[&str] {
        &["acag-test"]
    }
}

fn make_test_skeleton(bone_count: u16) -> Skeleton3D {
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

    Skeleton3D::new(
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

fn make_simple_graph() -> AnimationGraph3D {
    // A minimal graph: one SampleClip node feeding an Output node.
    AnimationGraph3D {
        skeleton_id: AssetId::NIL,
        nodes: vec![
            GraphNode::SampleClip {
                clip: (AssetId::NIL).into(),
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
schema = {FIXTURE_CATALOG_SCHEMA}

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
    acacia_loader::engine::handle_set_loading(&handle);
    assert!(acacia_loader::engine::handle_set_loaded(&handle, value));
    handle
}

fn keyframe<T>(time: f32, value: T) -> CurveKey<T> {
    CurveKey::new(time, value)
}

fn make_translation_clip(skeleton_id: AssetId, x_at_one_second: f32) -> AnimationClip3D {
    let mut clip = AnimationClip3D::new(skeleton_id, 1.0, 30.0);
    clip.loop_mode = LoopMode::Once;
    clip.tracks.resident_mut().unwrap().bones.push(BoneTrack {
        bone_index: 0,
        translations: Curve::new(
            vec![
                keyframe(0.0, Vector3::ZERO),
                keyframe(1.0, Vector3::new(x_at_one_second, 0.0, 0.0)),
            ],
            CurveInterpolation::Linear,
        ).unwrap(),
        rotations: Curve::new(
            vec![keyframe(0.0, Quaternion::IDENTITY), keyframe(1.0, Quaternion::IDENTITY)],
            CurveInterpolation::Linear,
        ).unwrap(),
        scales: Curve::new(
            vec![keyframe(0.0, Vector3::ONE), keyframe(1.0, Vector3::ONE)],
            CurveInterpolation::Linear,
        ).unwrap(),
    });
    clip
}

fn make_root_motion_clip(skeleton_id: AssetId, x_at_one_second: f32) -> AnimationClip3D {
    let mut clip = AnimationClip3D::new(skeleton_id, 1.0, 30.0);
    clip.loop_mode = LoopMode::Once;
    clip.root_motion = Some(RootMotionTrack {
        translations: Curve::new(
            vec![
                keyframe(0.0, Vector3::ZERO),
                keyframe(1.0, Vector3::new(x_at_one_second, 0.0, 0.0)),
            ],
            CurveInterpolation::Linear,
        ).unwrap(),
        rotations: Curve::new(
            vec![keyframe(0.0, Quaternion::IDENTITY), keyframe(1.0, Quaternion::IDENTITY)],
            CurveInterpolation::Linear,
        ).unwrap(),
    });
    clip
}

fn server_with_clips(clips: &[(AssetId, AnimationClip3D)]) -> AssetServer {
    let mut server = AssetServer::new();
    server.register_loader(AnimationClip3DLoader);
    for (id, clip) in clips {
        let bytes = crate::asset_codec::encode(clip).expect("serialize clip");
        let handle = server.load_from_bytes::<AnimationClip3D>(*id, &bytes);
        assert_eq!(handle.state(), AssetState::Loaded);
    }
    server
}

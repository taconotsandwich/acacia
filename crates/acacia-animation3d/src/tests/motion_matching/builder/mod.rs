use super::*;
use crate::clip::{BoneTrack, LoopMode};
use crate::curve::{AnimationCurve, InterpolationMode, Keyframe};
use crate::skeleton::{BoneTransform, Skeleton};
use glam::{Mat4, Quat, Vec3};
use serde::Serialize;

fn kf<T: Serialize>(time: f32, value: T) -> Keyframe<T> {
    Keyframe { time, value }
}

fn test_skeleton() -> Skeleton {
    Skeleton::new(
        vec!["Root".into(), "Foot".into()],
        vec![-1, 0],
        vec![
            BoneTransform::IDENTITY,
            BoneTransform {
                translation: Vec3::new(0.0, -1.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        ],
        vec![Mat4::IDENTITY; 2],
    )
}

fn moving_clip(skeleton_id: AssetId) -> AnimationClip3D {
    let mut clip = AnimationClip3D::new(skeleton_id, 1.0, 30.0);
    clip.loop_mode = LoopMode::Once;
    clip.tracks.resident_mut().unwrap().bones.push(BoneTrack {
        bone_index: 0,
        translations: AnimationCurve::new(
            vec![kf(0.0, Vec3::ZERO), kf(1.0, Vec3::new(1.0, 0.0, 0.0))],
            InterpolationMode::Linear,
        ),
        rotations: AnimationCurve::new(
            vec![kf(0.0, Quat::IDENTITY), kf(1.0, Quat::IDENTITY)],
            InterpolationMode::Linear,
        ),
        scales: AnimationCurve::new(
            vec![kf(0.0, Vec3::ONE), kf(1.0, Vec3::ONE)],
            InterpolationMode::Linear,
        ),
    });
    clip
}

#[test]
fn test_build_database_samples_clips() {
    let skeleton_id = AssetId::new();
    let skeleton = test_skeleton();
    let clip = moving_clip(skeleton_id);
    let clip_id = AssetId::new();
    let config = MotionDatabaseBuildConfig {
        sample_rate: 2.0,
        pose_bones: vec![1],
        trajectory_times: vec![0.25, 0.5],
        weights: FeatureWeights::default(),
    };

    let mut server = AssetServer::new();
    server.register_loader(crate::clip::AnimationClipLoader3D);
    server.register_loader(crate::skeleton::SkeletonLoader);
    crate::test_assets::load(&mut server, skeleton_id, &skeleton);
    let clip_handle = crate::test_assets::load(&mut server, clip_id, &clip);
    assert!(clip_handle.get().is_some());
    let db = build_database(skeleton_id, &skeleton, &[clip_id.into()], &server, &config).unwrap();

    assert_eq!(db.schema.skeleton_id, skeleton_id);
    assert!(db.schema.matches(&skeleton));
    assert_eq!(db.schema.pose_bones, [1]);
    assert_eq!(db.schema.trajectory_times, [0.25, 0.5]);
    assert_eq!(db.clips, vec![clip_id.into()]);
    assert_eq!(db.sample_rate, 2.0);
    assert_eq!(db.frame_count, 2);
    assert_eq!(db.schema.dimension(), 14);
    assert_eq!(db.features.len(), 2 * 14);
    assert_eq!(db.clip_indices, vec![0, 0]);
    assert_eq!(db.clip_times, vec![0.0, 0.5]);

    // Undo the normalization: group 0 is the foot position, group 1 its velocity.
    let raw = |frame: usize, dimension: usize, group: usize| {
        db.frame(frame).unwrap()[dimension] * db.schema.scales[group] + db.schema.mean[dimension]
    };
    let close = |actual: f32, expected: f32| {
        assert!((actual - expected).abs() < 1e-5, "{actual} != {expected}");
    };
    close(raw(0, 0, 0), 0.0);
    close(raw(1, 0, 0), 0.5);
    close(raw(1, 1, 0), -1.0);
    close(raw(0, 3, 1), 0.0);
    close(raw(1, 3, 1), 1.0);
    // Without root motion the trajectory never moves: that group keeps scale 1.
    assert_eq!(db.schema.scales[2..], [1.0, 1.0]);
    for dimension in 0..14 {
        let mean = (db.frame(0).unwrap()[dimension] + db.frame(1).unwrap()[dimension]) / 2.0;
        close(mean, 0.0);
    }
}

#[test]
fn build_rejects_invalid_schema_inputs() {
    let skeleton = test_skeleton();
    let server = AssetServer::new();
    for (pose_bones, trajectory_times, message) in [
        (vec![1, 1], vec![0.5], "pose bones must be unique"),
        (vec![2], vec![0.5], "pose bone index exceeds the skeleton"),
        (
            vec![0],
            vec![0.5, 0.25],
            "trajectory times must be finite, positive and strictly increasing",
        ),
        (
            Vec::new(),
            Vec::new(),
            "the feature schema has no pose bones or trajectory times",
        ),
    ] {
        let config = MotionDatabaseBuildConfig {
            pose_bones,
            trajectory_times,
            ..MotionDatabaseBuildConfig::default()
        };
        let error = build_database(AssetId::new(), &skeleton, &[], &server, &config).unwrap_err();
        assert!(
            matches!(error, MotionDatabaseBuildError::InvalidConfig(reason) if reason == message),
            "{error}"
        );
    }
}

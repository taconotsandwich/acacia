use super::*;
use crate::clip::{BoneTrack, RootMotionTrack};
use crate::skeleton::{BoneTransform, Skeleton3D};
use acacia_animation_core::LoopMode;
use acacia_core::engine::ToScript;
use acacia_core::{Quaternion, Vector3};
use acacia_curve::{Curve, CurveInterpolation, CurveKey};
use glam::{Mat4, Quat, Vec3};
use std::sync::Arc;

fn kf<T>(time: f32, value: T) -> CurveKey<T> {
    CurveKey::new(time, value)
}

fn test_skeleton() -> Skeleton3D {
    Skeleton3D::new(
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

fn moving_clip(skeleton_id: AssetId, loop_mode: LoopMode) -> AnimationClip3D {
    let mut clip = AnimationClip3D::new(skeleton_id, 1.0, 30.0);
    clip.loop_mode = loop_mode;
    clip.tracks.resident_mut().unwrap().bones.push(BoneTrack {
        bone_index: 0,
        translations: Curve::new(
            vec![kf(0.0, Vector3::ZERO), kf(1.0, Vector3::new(1.0, 0.0, 0.0))],
            CurveInterpolation::Linear,
        )
        .unwrap(),
        rotations: Curve::new(
            vec![kf(0.0, Quaternion::IDENTITY), kf(1.0, Quaternion::IDENTITY)],
            CurveInterpolation::Linear,
        )
        .unwrap(),
        scales: Curve::new(
            vec![kf(0.0, Vector3::ONE), kf(1.0, Vector3::ONE)],
            CurveInterpolation::Linear,
        )
        .unwrap(),
    });
    clip
}

/// Clips bound to `skeleton_id`, each under a fresh clip id.
fn bind(skeleton_id: AssetId, clips: Vec<AnimationClip3D>) -> Vec<(AnimationClipSource, LoadedClipSource<'static>)> {
    clips
        .into_iter()
        .map(|clip| {
            let loaded = LoadedClipSource::from_assets(Arc::new(clip), skeleton_id, None).unwrap();
            (AnimationClipSource::from(AssetId::new()), loaded)
        })
        .collect()
}

fn config(trajectory_times: Vec<f32>) -> MotionDatabaseBuildConfig {
    MotionDatabaseBuildConfig {
        sample_rate: 2.0,
        pose_bones: vec!["Foot".into()],
        trajectory_times,
        weights: FeatureWeights::default(),
    }
}

/// Undo the normalization of one dimension of one frame.
fn raw(db: &MotionDatabase, frame: usize, dimension: usize, group: usize) -> f32 {
    db.frame(frame).unwrap()[dimension] * db.schema.scales[group] + db.schema.mean[dimension]
}

fn close(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 1e-5, "{actual} != {expected}");
}

#[test]
fn test_build_database_samples_clips() {
    let skeleton_id = AssetId::new();
    let skeleton = test_skeleton();
    let clips = bind(skeleton_id, vec![moving_clip(skeleton_id, LoopMode::Once)]);
    let db = build_database(skeleton_id, &skeleton, &clips, &config(vec![0.25, 0.5])).unwrap();

    assert_eq!(db.schema.skeleton_id, skeleton_id);
    assert!(db.schema.matches(&skeleton));
    assert_eq!(db.schema.pose_bones, [1]);
    assert_eq!(db.schema.trajectory_times, [0.25, 0.5]);
    assert_eq!(db.clips, vec![clips[0].0]);
    assert_eq!(db.sample_rate, 2.0);
    assert_eq!(db.frame_count, 2);
    assert_eq!(db.schema.dimension(), 14);
    assert_eq!(db.features.len(), 2 * 14);
    assert_eq!(db.clip_indices, vec![0, 0]);
    assert_eq!(db.clip_times, vec![0.0, 0.5]);

    // Group 0 is the foot position, group 1 its velocity. A clip that does
    // not loop has no motion before its first frame.
    close(raw(&db, 0, 0, 0), 0.0);
    close(raw(&db, 1, 0, 0), 0.5);
    close(raw(&db, 1, 1, 0), -1.0);
    close(raw(&db, 0, 3, 1), 0.0);
    close(raw(&db, 1, 3, 1), 1.0);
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
    for (pose_bones, trajectory_times, message) in [
        (vec!["Foot", "Foot"], vec![0.5], "pose bones must be unique"),
        (
            vec!["Root"],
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
            pose_bones: pose_bones.into_iter().map(String::from).collect(),
            ..config(trajectory_times)
        };
        let error = build_database(AssetId::new(), &skeleton, &[], &config).unwrap_err();
        assert!(
            matches!(error, MotionDatabaseBuildError::InvalidConfig(reason) if reason == message),
            "{error}"
        );
    }
}

#[test]
fn pose_bones_resolve_by_unique_name() {
    let mut skeleton = test_skeleton();
    let hand = MotionDatabaseBuildConfig {
        pose_bones: vec!["Hand".into()],
        ..config(vec![0.5])
    };
    let error = build_database(AssetId::new(), &skeleton, &[], &hand).unwrap_err();
    assert!(
        matches!(error, MotionDatabaseBuildError::MissingBone(ref bone) if bone == "Hand"),
        "{error}"
    );
    skeleton.bone_names[0] = "Foot".into();
    let error = build_database(AssetId::new(), &skeleton, &[], &config(vec![0.5])).unwrap_err();
    assert!(
        matches!(error, MotionDatabaseBuildError::AmbiguousBone(ref bone) if bone == "Foot"),
        "{error}"
    );
}

#[test]
fn looping_clip_first_frame_moves_from_its_last_pose() {
    let skeleton_id = AssetId::new();
    let skeleton = Arc::new(test_skeleton());
    let clips = bind(skeleton_id, vec![moving_clip(skeleton_id, LoopMode::Loop)]);
    let db = build_database(skeleton_id, &skeleton, &clips, &config(vec![0.5])).unwrap();
    let loaded = &clips[0].1;
    let dt = 1.0 / db.sample_rate;
    let pose = |time| {
        let mut pose = PoseBuffer::from_rest_pose(&skeleton);
        loaded
            .sample(&skeleton, time, &mut pose, &mut ClipSamplingScratch::default())
            .unwrap();
        pose
    };
    let trajectory = [TrajectoryPoint::from_root_motion(
        loaded.root_motion_delta(0.0, 0.5).unwrap(),
    )];
    let wrapped = pose(loaded.clip.duration - dt);
    let query = db.schema.encode(&skeleton, &pose(0.0), Some(&wrapped), dt, &trajectory);
    // Velocities are the second group: three values for the one pose bone.
    let velocities = 3..6;
    assert_eq!(query[velocities.clone()], db.frame(0).unwrap()[velocities]);
    // The foot runs from x = 0.5 back to x = 0 across the loop seam.
    close(raw(&db, 0, 3, 1), -1.0);
}

#[test]
fn once_clip_trajectory_stops_at_the_last_root_position() {
    let skeleton_id = AssetId::new();
    let skeleton = test_skeleton();
    let mut clip = moving_clip(skeleton_id, LoopMode::Once);
    clip.root_motion = Some(RootMotionTrack {
        translations: Curve::new(
            vec![kf(0.0, Vector3::ZERO), kf(1.0, (Vec3::Z * 2.0).to_script())],
            CurveInterpolation::Linear,
        )
        .unwrap(),
        rotations: Curve::new(Vec::new(), CurveInterpolation::Linear).unwrap(),
    });
    let clips = bind(skeleton_id, vec![clip]);
    let db = build_database(skeleton_id, &skeleton, &clips, &config(vec![0.25, 0.75])).unwrap();
    // Trajectory positions are the third group, (x, z) per trajectory time:
    // z of the 0.25 s point is dimension 7, z of the 0.75 s point dimension 9.
    close(raw(&db, 0, 7, 2), 0.5);
    close(raw(&db, 0, 9, 2), 1.5);
    close(raw(&db, 1, 7, 2), 0.5);
    // 0.5 s + 0.75 s is past the end: the point stops at the clip's last root position.
    close(raw(&db, 1, 9, 2), 1.0);
}

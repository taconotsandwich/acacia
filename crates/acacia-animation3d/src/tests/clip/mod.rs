use super::*;
use acacia_core::engine::ToScript;
use acacia_curve::{Curve, CurveInterpolation, CurveKey};
use glam::Mat4;

mod acl_curve;
mod acl_keyframes;
mod acl_v10_fixtures;
mod compression;

fn kf<T>(time: f32, value: T) -> CurveKey<T> {
    CurveKey::new(time, value)
}

fn make_skeleton(bone_count: u16) -> Skeleton3D {
    Skeleton3D::new(
        (0..bone_count).map(|i| format!("bone_{i}")).collect(),
        (0..bone_count as i16).map(|i| if i == 0 { -1 } else { 0 }).collect(),
        vec![BoneTransform::IDENTITY; bone_count as usize],
        vec![Mat4::IDENTITY; bone_count as usize],
    )
}

fn make_clip(duration: f32, loop_mode: LoopMode) -> AnimationClip3D {
    let mut clip = AnimationClip3D::new(AssetId::default(), duration, 30.0);
    clip.loop_mode = loop_mode;
    clip
}

// -----------------------------------------------------------------------
// wrap_time tests
// -----------------------------------------------------------------------

#[test]
fn test_wrap_time_once() {
    let clip = make_clip(2.0, LoopMode::Once);

    // Clamps below zero
    assert!((clip.wrap_time(-1.0) - 0.0).abs() < 1e-6);
    // Within range, unchanged
    assert!((clip.wrap_time(1.0) - 1.0).abs() < 1e-6);
    // Clamps above duration
    assert!((clip.wrap_time(5.0) - 2.0).abs() < 1e-6);
    // Exact boundaries
    assert!((clip.wrap_time(0.0) - 0.0).abs() < 1e-6);
    assert!((clip.wrap_time(2.0) - 2.0).abs() < 1e-6);
}

#[test]
fn test_wrap_time_loop() {
    let clip = make_clip(2.0, LoopMode::Loop);

    // Basic wrap
    assert!((clip.wrap_time(3.0) - 1.0).abs() < 1e-6);
    // Exact multiple wraps to 0
    assert!((clip.wrap_time(4.0) - 0.0).abs() < 1e-6);
    // Negative time wraps correctly
    assert!((clip.wrap_time(-0.5) - 1.5).abs() < 1e-6);
    assert!((clip.wrap_time(-2.0) - 0.0).abs() < 1e-6);
    // Within range, unchanged
    assert!((clip.wrap_time(1.5) - 1.5).abs() < 1e-6);
}

#[test]
fn test_wrap_time_pingpong() {
    let clip = make_clip(2.0, LoopMode::PingPong);

    // Forward half of first cycle
    assert!((clip.wrap_time(0.5) - 0.5).abs() < 1e-6);
    assert!((clip.wrap_time(2.0) - 2.0).abs() < 1e-6);
    // Backward half of first cycle: t=3.0 -> 4.0 - 3.0 = 1.0
    assert!((clip.wrap_time(3.0) - 1.0).abs() < 1e-6);
    // Back to zero at t=4.0 (full cycle)
    assert!((clip.wrap_time(4.0) - 0.0).abs() < 1e-6);
    // Negative time
    assert!((clip.wrap_time(-1.0) - 1.0).abs() < 1e-6);
}

// -----------------------------------------------------------------------
// sample tests
// -----------------------------------------------------------------------

#[test]
fn test_sample_writes_animated_bones_only() {
    let skel = make_skeleton(3);
    let mut output = PoseBuffer::from_rest_pose(&skel);

    // Modify bone 1 in the output to a known non-identity value so we can
    // verify it stays unchanged (it has no track).
    let sentinel = BoneTransform {
        translation: Vec3::new(99.0, 99.0, 99.0),
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };
    output.transforms[1] = sentinel;

    // Create a clip with a single track for bone 0.
    let mut clip = make_clip(1.0, LoopMode::Once);
    clip.tracks.resident_mut().unwrap().bones.push(BoneTrack {
        bone_index: 0,
        translations: Curve::new(
            vec![kf(0.0, Vector3::ZERO), kf(1.0, Vector3::new(5.0, 0.0, 0.0))],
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

    clip.sample(0.5, &skel, &mut output).unwrap();

    // Bone 0 should be animated (translation interpolated to (2.5, 0, 0)).
    assert!((output.transforms[0].translation.x - 2.5).abs() < 1e-5);
    assert!((output.transforms[0].translation.y - 0.0).abs() < 1e-5);

    // Bone 1 should be untouched (sentinel value).
    assert!((output.transforms[1].translation.x - 99.0).abs() < 1e-5);
    assert!((output.transforms[1].translation.y - 99.0).abs() < 1e-5);

    // Bone 2 should also be untouched (identity from rest pose).
    assert!((output.transforms[2].translation.x - 0.0).abs() < 1e-5);
}

#[test]
fn sample_partial_trs_track_preserves_rest_pose_components() {
    let mut skel = make_skeleton(1);
    let rest_rotation = Quat::from_rotation_y(0.75);
    let rest_scale = Vec3::new(2.0, 3.0, 4.0);
    skel.rest_pose[0] = BoneTransform {
        translation: Vec3::new(1.0, 2.0, 3.0),
        rotation: rest_rotation,
        scale: rest_scale,
    };
    let mut output = PoseBuffer::new(1);
    output.transforms[0] = BoneTransform {
        translation: Vec3::splat(99.0),
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };

    let mut clip = make_clip(1.0, LoopMode::Once);
    clip.tracks.resident_mut().unwrap().bones.push(BoneTrack {
        bone_index: 0,
        translations: Curve::new(
            vec![
                kf(0.0, Vector3::new(1.0, 2.0, 3.0)),
                kf(1.0, Vector3::new(5.0, 2.0, 3.0)),
            ],
            CurveInterpolation::Linear,
        )
        .unwrap(),
        rotations: Curve::new(Vec::new(), CurveInterpolation::Linear).unwrap(),
        scales: Curve::new(Vec::new(), CurveInterpolation::Linear).unwrap(),
    });

    clip.sample(0.5, &skel, &mut output).unwrap();

    assert_eq!(output.transforms[0].translation, Vec3::new(3.0, 2.0, 3.0));
    assert_eq!(output.transforms[0].rotation, rest_rotation);
    assert_eq!(output.transforms[0].scale, rest_scale);
}

#[test]
fn stepped_clip_holds_each_key_from_its_time_through_the_end() {
    let skel = make_skeleton(1);
    let mut output = PoseBuffer::from_rest_pose(&skel);
    let turned = Quat::from_rotation_y(0.5);
    let mut clip = make_clip(1.0, LoopMode::Once);
    clip.tracks.resident_mut().unwrap().bones.push(BoneTrack {
        bone_index: 0,
        translations: Curve::new(
            vec![
                kf(0.0, Vector3::ZERO),
                kf(0.5, Vector3::UNIT_X),
                kf(1.0, Vector3::UNIT_Y),
            ],
            CurveInterpolation::Step,
        )
        .unwrap(),
        rotations: Curve::new(
            vec![kf(0.0, Quaternion::IDENTITY), kf(1.0, turned.to_script())],
            CurveInterpolation::Step,
        )
        .unwrap(),
        scales: Curve::new(Vec::new(), CurveInterpolation::Step).unwrap(),
    });

    for (loop_mode, time, translation, rotation) in [
        (LoopMode::Once, 0.25, Vec3::ZERO, Quat::IDENTITY),
        (LoopMode::Once, 0.5, Vec3::X, Quat::IDENTITY),
        (LoopMode::Once, 1.0, Vec3::Y, turned),
        (LoopMode::Once, 3.0, Vec3::Y, turned),
        (LoopMode::PingPong, 1.0, Vec3::Y, turned),
    ] {
        clip.loop_mode = loop_mode;
        clip.sample(time, &skel, &mut output).unwrap();
        let sampled = output.transforms[0];
        assert_eq!(sampled.translation, translation, "{loop_mode:?} at {time}");
        assert_eq!(sampled.rotation, rotation, "{loop_mode:?} at {time}");
    }
}

#[test]
fn test_animation_clip_loader_round_trip() {
    let mut clip = make_clip(1.0, LoopMode::Once);
    clip.tracks.resident_mut().unwrap().bones.push(BoneTrack {
        bone_index: 0,
        translations: Curve::new(
            vec![kf(0.0, Vector3::ZERO), kf(1.0, Vector3::new(2.0, 0.0, 0.0))],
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
    let bytes = crate::asset_codec::encode(&clip).expect("serialize clip");

    let loader = AnimationClip3DLoader;
    let mut ctx = LoadContext::new(AssetId::new());
    let loaded = loader.load(&bytes, &mut ctx).expect("load clip");

    assert_eq!(loaded.skeleton_id, clip.skeleton_id);
    assert_eq!(loaded.duration, clip.duration);
    assert_eq!(loaded.sample_rate, clip.sample_rate);
    assert_eq!(loaded.tracks.resident().unwrap().bones.len(), 1);
    assert_eq!(loaded.tracks.resident().unwrap().bones[0].bone_index, 0);
}

#[test]
fn test_animation_clip_loads_from_bytes_without_its_skeleton() {
    // World hydration and the editor viewport seed clips with no catalog entry
    // for the skeleton, so a clip must not wait for it.
    let mut server = acacia_loader::AssetServer::new();
    server.register_loader(AnimationClip3DLoader);
    let clip = AnimationClip3D::new(AssetId::new(), 1.0, 30.0);
    let handle = server.load_from_bytes::<AnimationClip3D>(AssetId::new(), &crate::asset_codec::encode(&clip).unwrap());
    server.process_dependencies();
    assert_eq!(
        handle.state(),
        acacia_core::AssetState::Loaded,
        "{:?}",
        acacia_loader::engine::handle_error(&handle)
    );
}

// -----------------------------------------------------------------------
// root motion tests
// -----------------------------------------------------------------------

#[test]
fn test_root_motion_delta() {
    let root_motion = RootMotionTrack {
        translations: Curve::new(
            vec![
                kf(0.0, Vector3::ZERO),
                kf(1.0, Vector3::new(2.0, 0.0, 0.0)),
                kf(2.0, Vector3::new(4.0, 0.0, 0.0)),
            ],
            CurveInterpolation::Linear,
        )
        .unwrap(),
        rotations: Curve::new(
            vec![kf(0.0, Quaternion::IDENTITY), kf(2.0, Quaternion::IDENTITY)],
            CurveInterpolation::Linear,
        )
        .unwrap(),
    };

    // Simple forward delta: from t=0.5 to t=1.5.
    // pos(0.5) = (1,0,0), pos(1.5) = (3,0,0), delta = (2,0,0).
    let (translation, rotation) = root_motion.compute_delta(0.5, 1.5, 2.0, LoopMode::Once);

    assert!((translation.x - 2.0).abs() < 1e-5);
    assert!((translation.y).abs() < 1e-5);
    assert!((translation.z).abs() < 1e-5);
    assert!(rotation.dot(Quat::IDENTITY).abs() > 0.999);
}

#[test]
fn test_root_motion_delta_loop_crossing() {
    // Linear motion from (0,0,0) at t=0 to (4,0,0) at t=2.
    let root_motion = RootMotionTrack {
        translations: Curve::new(
            vec![kf(0.0, Vector3::ZERO), kf(2.0, Vector3::new(4.0, 0.0, 0.0))],
            CurveInterpolation::Linear,
        )
        .unwrap(),
        rotations: Curve::new(
            vec![kf(0.0, Quaternion::IDENTITY), kf(2.0, Quaternion::IDENTITY)],
            CurveInterpolation::Linear,
        )
        .unwrap(),
    };

    // Loop crossing: prev=1.5, curr=0.5, duration=2.0.
    // Delta = (pos(2.0) - pos(1.5)) + (pos(0.5) - pos(0.0))
    //       = (4 - 3) + (1 - 0) = 2.0
    let (translation, _rotation) = root_motion.compute_delta(1.5, 0.5, 2.0, LoopMode::Loop);

    assert!((translation.x - 2.0).abs() < 1e-5);
}

#[test]
fn test_root_motion_delta_raw_full_loop() {
    let root_motion = RootMotionTrack {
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
    };

    let (translation, rotation) = root_motion.compute_delta_raw_loop(0.0, 1.0, 1.0);

    assert!((translation.x - 1.0).abs() < 1e-5);
    assert!(rotation.dot(Quat::IDENTITY).abs() > 0.999);
}

#[test]
fn test_root_motion_delta_raw_reverse_loop() {
    let root_motion = RootMotionTrack {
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
    };

    let (translation, rotation) = root_motion.compute_delta_raw_loop(0.5, 0.25, 1.0);

    assert!((translation.x + 0.25).abs() < 1e-5);
    assert!(rotation.dot(Quat::IDENTITY).abs() > 0.999);
}

#[test]
fn test_root_motion_delta_raw_composes_rotated_loop_translation() {
    let root_motion = RootMotionTrack {
        translations: Curve::new(
            vec![kf(0.0, Vector3::ZERO), kf(1.0, Vector3::new(1.0, 0.0, 0.0))],
            CurveInterpolation::Linear,
        )
        .unwrap(),
        rotations: Curve::new(
            vec![
                kf(0.0, Quaternion::IDENTITY),
                kf(1.0, Quat::from_rotation_y(std::f32::consts::PI).to_script()),
            ],
            CurveInterpolation::Linear,
        )
        .unwrap(),
    };

    let (translation, rotation) = root_motion.compute_delta_raw_loop(0.0, 2.0, 1.0);

    assert!(translation.length() < 1e-5);
    assert!(rotation.dot(Quat::IDENTITY).abs() > 0.999);

    let (translation, rotation) = root_motion.compute_delta_raw_loop(1.0, 2.0, 1.0);

    assert!((translation.x - 1.0).abs() < 1e-5);
    assert!(translation.z.abs() < 1e-5);
    assert!(rotation.dot(Quat::from_rotation_y(std::f32::consts::PI)).abs() > 0.999);
}

#[test]
fn test_root_motion_delta_once_uses_relative_transform_space() {
    let root_motion = RootMotionTrack {
        translations: Curve::new(
            vec![kf(0.0, Vector3::ZERO), kf(1.0, Vector3::new(1.0, 0.0, 0.0))],
            CurveInterpolation::Linear,
        )
        .unwrap(),
        rotations: Curve::new(
            vec![
                kf(0.0, Quaternion::IDENTITY),
                kf(1.0, Quat::from_rotation_y(std::f32::consts::FRAC_PI_2).to_script()),
            ],
            CurveInterpolation::Linear,
        )
        .unwrap(),
    };

    let (translation, rotation) = root_motion.compute_delta(0.5, 1.0, 1.0, LoopMode::Once);
    let expected_translation = Quat::from_rotation_y(-std::f32::consts::FRAC_PI_4) * Vec3::new(0.5, 0.0, 0.0);

    assert!((translation - expected_translation).length() < 1e-5);
    assert!(rotation.dot(Quat::from_rotation_y(std::f32::consts::FRAC_PI_4)).abs() > 0.999);
}

#[test]
fn test_root_motion_delta_raw_loop_uses_start_relative_transform_space() {
    let start_rotation = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
    let root_motion = RootMotionTrack {
        translations: Curve::new(
            vec![kf(0.0, Vector3::ZERO), kf(1.0, Vector3::new(1.0, 0.0, 0.0))],
            CurveInterpolation::Linear,
        )
        .unwrap(),
        rotations: Curve::new(
            vec![kf(0.0, start_rotation.to_script()), kf(1.0, start_rotation.to_script())],
            CurveInterpolation::Linear,
        )
        .unwrap(),
    };

    let (translation, rotation) = root_motion.compute_delta_raw_loop(0.0, 1.0, 1.0);
    let expected_translation = start_rotation.conjugate() * Vec3::new(1.0, 0.0, 0.0);

    assert!((translation - expected_translation).length() < 1e-5);
    assert!(rotation.dot(Quat::IDENTITY).abs() > 0.999);
}

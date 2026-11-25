use super::*;
use crate::retarget_authoring::{
    BonePath, RetargetBoneMapping, RetargetMapDescriptor, RetargetTranslation, UnmappedBonePolicy,
};
use acacia_animation3d::BoneTransform;
use acacia_animation3d::clip::BoneTrack;
use acacia_animation3d::curve::{AnimationCurve, InterpolationMode, Keyframe};
use glam::Quat;

fn fixture() -> (RetargetMapDocument, Skeleton, Skeleton, AnimationClip3D) {
    let source = Skeleton::new(
        vec!["root".into()],
        vec![-1],
        vec![BoneTransform::IDENTITY],
        vec![Mat4::IDENTITY],
    );
    let target = Skeleton::new(
        vec!["pelvis".into(), "child".into()],
        vec![-1, 0],
        vec![
            BoneTransform {
                translation: Vec3::X * 10.0,
                ..BoneTransform::IDENTITY
            },
            BoneTransform {
                translation: Vec3::Y * 3.0,
                ..BoneTransform::IDENTITY
            },
        ],
        vec![Mat4::IDENTITY; 2],
    );
    let descriptor = RetargetMapDescriptor {
        source_skeleton: AssetId::new(),
        target_skeleton: AssetId::new(),
        mappings: vec![RetargetBoneMapping {
            source: BonePath::new(["root"]),
            target: BonePath::new(["pelvis"]),
            optional: false,
            translation: RetargetTranslation::ScaledDelta,
            relative_scale: false,
        }],
        chains: Vec::new(),
        unmapped_bones: UnmappedBonePolicy::RestPose,
        rest_alignment: Quat::IDENTITY,
        translation_scale: 2.0,
        root_motion: None,
    };
    let mut clip = AnimationClip3D::new(descriptor.source_skeleton, 1.0, 30.0);
    clip.tracks.resident_mut().unwrap().bones.push(BoneTrack {
        bone_index: 0,
        translations: AnimationCurve::new(
            vec![
                Keyframe {
                    time: 0.0,
                    value: Vec3::ZERO,
                },
                Keyframe {
                    time: 1.0,
                    value: Vec3::X * 4.0,
                },
            ],
            InterpolationMode::Linear,
        ),
        rotations: AnimationCurve::new(vec![], InterpolationMode::Linear),
        scales: AnimationCurve::new(vec![], InterpolationMode::Linear),
    });
    (
        RetargetMapDocument::new(descriptor).unwrap(),
        source,
        target,
        clip,
    )
}

#[test]
fn scrub_uses_runtime_retargeting_and_preserves_unmapped_target_rest_pose() {
    let (document, source, target, clip) = fixture();
    let bytes = document.source_bytes().to_vec();
    let mut preview = RetargetMotionPreview::new(&document, source, target, clip).unwrap();
    let mid = preview.sample(0.5).unwrap();
    assert_eq!(mid.source.model_matrices[0][12], 2.0);
    assert_eq!(mid.target.model_matrices[0][12], 14.0);
    assert_eq!(mid.target.model_matrices[1][12], 14.0);
    assert_eq!(mid.target.model_matrices[1][13], 3.0);
    assert_eq!(mid.target.parents, [None, Some(0)]);
    assert_eq!(
        preview.sample(0.0).unwrap().target.model_matrices[0][12],
        10.0
    );
    assert_eq!(preview.sample(0.5).unwrap(), mid);
    assert_eq!(document.source_bytes(), bytes);
    for time in [-1.0, 1.1, f32::NAN, f32::INFINITY] {
        assert!(preview.sample(time).is_err());
    }
}

#[test]
fn mismatched_clip_identity_and_invalid_duration_do_not_show_an_unretargeted_pose() {
    let (document, source, target, mut clip) = fixture();
    clip.skeleton_id = AssetId::new();
    assert!(matches!(
        RetargetMotionPreview::new(&document, source.clone(), target.clone(), clip.clone()),
        Err(RetargetAuthoringError::Sampling(_))
    ));
    clip.skeleton_id = document.descriptor().source_skeleton;
    clip.duration = f32::NAN;
    assert!(RetargetMotionPreview::new(&document, source, target, clip).is_err());
}

#[test]
fn invalid_scrub_preserves_the_last_valid_frame_but_missing_dependencies_clear_it() {
    let (document, source, target, clip) = fixture();
    let id = AssetId::new();
    let mut state = RetargetPreviewState::new(
        id,
        0.5,
        RetargetMotionPreview::new(&document, source, target, clip),
    );
    let previous = state.snapshot.clone();
    assert!(state.scrub(f32::NAN).is_err());
    assert_eq!(state.snapshot, previous);
    let missing = RetargetPreviewState::new(
        id,
        previous.time,
        Err(RetargetAuthoringError::Source("missing clip".into())),
    );
    assert!(missing.snapshot.pose.is_err());
    assert_eq!(missing.snapshot.time, 0.5);
}

#[test]
fn rest_comparison_needs_no_clip_and_uses_hierarchy_transforms_not_bind_matrices() {
    let (document, source, target, _) = fixture();
    let mut draft = crate::retarget_authoring::RetargetEditorSession::new(
        AssetId::new(),
        "map.acaciadata".into(),
        document,
    );
    assert!(draft.snapshot().rest_pose_preview().is_none());
    draft.set_validation(
        Ok(()),
        Some(crate::project::inspect_skeleton(&source).unwrap()),
        Some(crate::project::inspect_skeleton(&target).unwrap()),
    );
    let snapshot = draft.snapshot();
    assert!(snapshot.preview.is_none());
    let rest = snapshot.rest_pose_preview().unwrap();
    assert_eq!(
        rest.source.model_matrices[0],
        Mat4::IDENTITY.to_cols_array()
    );
    assert_eq!(rest.target.model_matrices[0][12], 10.0);
    assert_eq!(rest.target.model_matrices[1][12], 10.0);
    assert_eq!(rest.target.model_matrices[1][13], 3.0);
    assert_eq!(rest.bounds_min, [0.0; 3]);
    assert_eq!(rest.bounds_max, [10.0, 3.0, 0.0]);
    assert!(!snapshot.dirty && !snapshot.can_undo);
}

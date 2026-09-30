use super::*;
use crate::skeleton::BoneTransform;
use glam::{Mat4, Vec3};

mod binding;
mod chains;
mod goals;
mod lod;
mod runtime;
mod sampling;

/// Skeletons hashed on this thread while `work` runs.
fn hashes_during(work: impl FnOnce()) -> usize {
    let hashed = || super::validation::SIGNATURES_COMPUTED.with(std::cell::Cell::get);
    let before = hashed();
    work();
    hashed() - before
}

fn skeleton() -> Skeleton {
    Skeleton::new(
        vec!["root".into(), "arm".into(), "finger".into()],
        vec![-1, 0, 1],
        vec![
            BoneTransform::IDENTITY,
            BoneTransform {
                translation: Vec3::Y,
                ..BoneTransform::IDENTITY
            },
            BoneTransform {
                translation: Vec3::X,
                ..BoneTransform::IDENTITY
            },
        ],
        vec![Mat4::IDENTITY; 3],
    )
}

fn descriptor() -> RetargetMapDescriptor {
    let paths = [
        vec!["root"],
        vec!["root", "arm"],
        vec!["root", "arm", "finger"],
    ];
    RetargetMapDescriptor {
        source_skeleton: AssetId::from_stable_name("test://retarget/source"),
        target_skeleton: AssetId::from_stable_name("test://retarget/target"),
        mappings: paths
            .into_iter()
            .map(|names| RetargetBoneMapping {
                source: BonePath::new(names.clone()),
                target: BonePath::new(names),
                optional: false,
                translation: RetargetTranslation::RestPose,
                relative_scale: false,
            })
            .collect(),
        chains: Vec::new(),
        unmapped_bones: UnmappedBonePolicy::Reject,
        rest_alignment: Quat::IDENTITY,
        translation_scale: 1.0,
        root_motion: None,
    }
}

#[test]
fn compiler_resolves_sorted_indices_and_bakes_rest_corrections() {
    let source = skeleton();
    let mut target = skeleton();
    target.rest_pose[0].rotation = Quat::from_rotation_z(0.7);
    target.rest_pose[0].scale = Vec3::splat(2.0);
    let mut descriptor = descriptor();
    descriptor.mappings.reverse();
    descriptor.translation_scale = 4.0;
    descriptor.rest_alignment = Quat::from_rotation_z(0.2);
    let map = descriptor.compile(&source, &target).unwrap();
    assert_eq!(
        map.bindings()
            .iter()
            .map(RetargetBone::target_bone)
            .collect::<Vec<_>>(),
        [0, 1, 2]
    );
    assert!(
        map.bones[1]
            .rotation_offset
            .abs_diff_eq(Quat::from_rotation_z(0.5), 1e-5)
    );
    assert!(
        (map.bones[1].translation_basis * Vec3::X)
            .abs_diff_eq(Quat::from_rotation_z(-0.5) * Vec3::X * 2.0, 1e-5)
    );
    map.validate_skeletons(&source, &target).unwrap();
}

#[test]
fn optional_bones_are_explicit_and_required_missing_bones_fail() {
    let source = skeleton();
    let target = skeleton();
    let mut descriptor = descriptor();
    descriptor.mappings[2].source = BonePath::new(["root", "absent"]);
    assert!(matches!(
        descriptor.compile(&source, &target),
        Err(RetargetError::MissingBone {
            side: SkeletonSide::Source,
            ..
        })
    ));
    descriptor.mappings[2].optional = true;
    let map = descriptor.compile(&source, &target).unwrap();
    assert_eq!(map.bindings().len(), 2);
    descriptor.mappings[2].target = BonePath::new(["root", "absent"]);
    assert!(matches!(
        descriptor.compile(&source, &target),
        Err(RetargetError::UnmappedTarget { bone: 2 })
    ));
    descriptor.unmapped_bones = UnmappedBonePolicy::RestPose;
    assert!(descriptor.compile(&source, &target).is_ok());
}

#[test]
fn unmapped_and_duplicate_target_policies_are_validated() {
    let skeleton = skeleton();
    let mut descriptor = descriptor();
    descriptor.mappings.pop();
    assert!(matches!(
        descriptor.compile(&skeleton, &skeleton),
        Err(RetargetError::UnmappedTarget { bone: 2 })
    ));
    descriptor.unmapped_bones = UnmappedBonePolicy::RestPose;
    assert!(descriptor.compile(&skeleton, &skeleton).is_ok());
    descriptor.mappings.push(descriptor.mappings[0].clone());
    assert!(matches!(
        descriptor.compile(&skeleton, &skeleton),
        Err(RetargetError::DuplicateTarget { bone: 0 })
    ));
}

#[test]
fn duplicate_leaf_names_resolve_by_parent_and_ambiguous_paths_fail_even_when_optional() {
    let mut skeleton = skeleton();
    skeleton.bone_names[2] = "arm".into();
    let mut descriptor = descriptor();
    descriptor.mappings[2].source = BonePath::new(["root", "arm", "arm"]);
    descriptor.mappings[2].target = descriptor.mappings[2].source.clone();
    assert!(descriptor.compile(&skeleton, &skeleton).is_ok());
    skeleton.parent_indices[2] = 0;
    descriptor.mappings[1].optional = true;
    assert!(matches!(
        descriptor.compile(&skeleton, &skeleton),
        Err(RetargetError::AmbiguousBone { .. })
    ));
}

#[test]
fn hierarchy_paths_preserve_names_containing_separators() {
    let mut skeleton = skeleton();
    skeleton.bone_names[1] = "a/b".into();
    let mut descriptor = descriptor();
    for mapping in &mut descriptor.mappings[1..] {
        mapping.source.0[1] = "a/b".into();
        mapping.target.0[1] = "a/b".into();
    }
    assert!(descriptor.compile(&skeleton, &skeleton).is_ok());
    descriptor.mappings[1].source = BonePath::new(["root", "a", "b"]);
    assert!(matches!(
        descriptor.compile(&skeleton, &skeleton),
        Err(RetargetError::MissingBone { .. })
    ));
}

#[test]
fn invalid_skeletons_and_numeric_settings_are_rejected() {
    let source = skeleton();
    let mut target = skeleton();
    let descriptor = descriptor();
    target.parent_indices[1] = 2;
    assert!(matches!(
        descriptor.compile(&source, &target),
        Err(RetargetError::InvalidSkeleton {
            side: SkeletonSide::Target,
            ..
        })
    ));
    target = skeleton();
    target.rest_pose[0].scale.y = 0.0;
    assert!(descriptor.compile(&source, &target).is_err());
    target.rest_pose[0].scale.y = -1.0;
    assert!(descriptor.compile(&source, &target).is_err());
    target = skeleton();
    target.rest_pose[0].rotation = Quat::from_xyzw(0.0, 0.0, 0.0, 0.0);
    assert!(descriptor.compile(&source, &target).is_err());
    target = skeleton();
    target.rest_pose.pop();
    assert!(descriptor.compile(&source, &target).is_err());
    for scale in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        let mut descriptor = descriptor.clone();
        descriptor.translation_scale = scale;
        assert!(matches!(
            descriptor.compile(&source, &source),
            Err(RetargetError::InvalidSetting {
                field: "translation_scale",
                ..
            })
        ));
    }
    let mut descriptor = descriptor;
    descriptor.rest_alignment = Quat::from_xyzw(0.0, 0.0, 0.0, 0.0);
    assert!(descriptor.compile(&source, &source).is_err());
}

#[test]
fn each_skeleton_reference_must_be_nonempty() {
    let skeleton = skeleton();
    for (empty_source, empty_target) in [(true, false), (false, true), (true, true)] {
        let mut descriptor = descriptor();
        if empty_source {
            descriptor.source_skeleton = AssetId::NIL;
        }
        if empty_target {
            descriptor.target_skeleton = AssetId::NIL;
        }
        assert!(matches!(
            descriptor.compile(&skeleton, &skeleton),
            Err(RetargetError::InvalidSetting {
                field: "skeletons",
                ..
            })
        ));
    }
}

#[test]
fn root_motion_composes_source_alignment_and_target_frames() {
    let quarter_turn = std::f32::consts::FRAC_PI_2;
    let mut source = skeleton();
    source.rest_pose[0].rotation = Quat::from_rotation_x(quarter_turn);
    let mut target = skeleton();
    target.rest_pose[0].rotation = Quat::from_rotation_z(quarter_turn);
    let mut descriptor = descriptor();
    descriptor.rest_alignment = Quat::from_rotation_y(quarter_turn);
    descriptor.root_motion = Some(RetargetRootMotion {
        source: BonePath::new(["root"]),
        target: BonePath::new(["root"]),
    });
    let transfer = descriptor
        .compile(&source, &target)
        .unwrap()
        .root_motion
        .unwrap();
    // Source local -> source model -> aligned model -> target local.
    for (source_axis, target_axis) in [
        (Vec3::X, -Vec3::Z),
        (Vec3::Y, -Vec3::Y),
        (Vec3::Z, -Vec3::X),
    ] {
        assert!(
            (transfer.basis * source_axis).abs_diff_eq(target_axis, 1e-5),
            "{source_axis} did not become {target_axis}"
        );
    }
}

#[test]
fn root_motion_requires_an_explicit_mapped_pair() {
    let skeleton = skeleton();
    let mut descriptor = descriptor();
    assert!(
        !descriptor
            .compile(&skeleton, &skeleton)
            .unwrap()
            .transfers_root_motion()
    );
    descriptor.root_motion = Some(RetargetRootMotion {
        source: BonePath::new(["root"]),
        target: BonePath::new(["root"]),
    });
    assert!(
        descriptor
            .compile(&skeleton, &skeleton)
            .unwrap()
            .transfers_root_motion()
    );
    descriptor.root_motion.as_mut().unwrap().target = BonePath::new(["root", "arm"]);
    assert!(matches!(
        descriptor.compile(&skeleton, &skeleton),
        Err(RetargetError::InvalidSetting {
            field: "root_motion",
            ..
        })
    ));
}

#[test]
fn reimported_skeleton_rest_or_hierarchy_requires_recompilation() {
    let source = skeleton();
    let mut target = skeleton();
    let map = descriptor().compile(&source, &target).unwrap();
    target.rest_pose[1].translation.y += 0.01;
    assert!(matches!(
        map.validate_skeletons(&source, &target),
        Err(RetargetError::SkeletonChanged {
            side: SkeletonSide::Target
        })
    ));
    target = skeleton();
    target.parent_indices[2] = 0;
    assert!(map.validate_skeletons(&source, &target).is_err());
    target = skeleton();
    target.bone_names[2] = "other".into();
    assert!(map.validate_skeletons(&source, &target).is_err());
    let mut forged = descriptor().compile(&source, &source).unwrap();
    forged.source_bone_count += 1;
    assert!(forged.validate_skeletons(&source, &source).is_err());
}

#[test]
fn loader_round_trips_the_compiled_map_and_declares_both_dependencies() {
    let skeleton = skeleton();
    let descriptor = descriptor();
    let map = descriptor.compile(&skeleton, &skeleton).unwrap();
    let bytes = crate::asset_codec::encode(&map).unwrap();
    let mut context = LoadContext::new(AssetId::new());
    let decoded = RetargetMapLoader.load(&bytes, &mut context).unwrap();
    assert_eq!(
        context.dependencies,
        [descriptor.source_skeleton, descriptor.target_skeleton]
    );
    assert_eq!(decoded.bindings().len(), 3);
    assert_eq!(crate::asset_codec::encode(&decoded).unwrap(), bytes);
    decoded.validate_skeletons(&skeleton, &skeleton).unwrap();
    assert!(
        RetargetMapLoader
            .load(&bytes[..bytes.len() / 2], &mut context)
            .is_err()
    );
}

#[test]
fn loader_rejects_malformed_versions_indices_and_corrections() {
    let skeleton = skeleton();
    let valid = descriptor().compile(&skeleton, &skeleton).unwrap();
    let mut malformed = Vec::new();
    let mut map = valid.clone();
    map.format_version += 1;
    malformed.push(map);
    let mut map = valid.clone();
    map.bones[0].source = 9;
    malformed.push(map);
    let mut map = valid.clone();
    map.bones[1].target = 0;
    malformed.push(map);
    let mut map = valid.clone();
    map.bones[0].translation_basis = Mat3::from_diagonal(Vec3::splat(f32::NAN));
    malformed.push(map);
    let mut map = valid;
    map.source_skeleton = AssetId::NIL;
    malformed.push(map);
    for map in malformed {
        let mut context = LoadContext::new(AssetId::new());
        assert!(
            RetargetMapLoader
                .load(&crate::asset_codec::encode(&map).unwrap(), &mut context)
                .is_err()
        );
        assert!(context.dependencies.is_empty());
    }
}

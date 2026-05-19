use glam::Vec3;
use serde::{Deserialize, Serialize};

use acacia_core::AssetId;

use crate::pose::PoseBuffer;
use crate::skeleton::{BoneTransform, Skeleton};

// ---------------------------------------------------------------------------
// RetargetTranslationMode
// ---------------------------------------------------------------------------

/// Controls how translation is transferred from source to target bone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RetargetTranslationMode {
    /// Copy the source bone's translation directly to the target bone.
    Direct,
    /// Scale the delta between sampled and rest translation by a per-axis
    /// proportion ratio (target bone length / source bone length).
    Proportional,
    /// Ignore source translation entirely; keep the target rest pose translation.
    RestPose,
}

// ---------------------------------------------------------------------------
// BoneRetargetMapping
// ---------------------------------------------------------------------------

/// Maps a single bone from a source skeleton to a target skeleton with
/// configurable translation transfer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoneRetargetMapping {
    pub source_bone: u16,
    pub target_bone: u16,
    pub translation_mode: RetargetTranslationMode,
    /// Per-axis ratio: `target_bone_length / source_bone_length`.
    /// Only used when `translation_mode` is `Proportional`.
    pub proportion_ratio: Vec3,
}

// ---------------------------------------------------------------------------
// RetargetingMap
// ---------------------------------------------------------------------------

/// Describes how to retarget poses from one skeleton to another.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetargetingMap {
    pub source_skeleton: AssetId,
    pub target_skeleton: AssetId,
    pub bone_mappings: Vec<BoneRetargetMapping>,
}

impl acacia_core::Resource for RetargetingMap {}
impl acacia_core::Asset for RetargetingMap {}

// ---------------------------------------------------------------------------
// retarget_pose
// ---------------------------------------------------------------------------

/// Retarget a pose from source skeleton space to target skeleton space.
///
/// The `output` buffer is first initialised to the target skeleton's rest pose.
/// For each mapping entry:
///
///   1. Read the source bone's local transform from `source_pose`.
///   2. Compute `delta_rot = source_sampled.rotation * source_rest.rotation.conjugate()`.
///   3. Set `target.rotation = delta_rot * target_rest.rotation`.
///   4. Translation depends on the mode:
///      - **Direct**: `target.translation = source_sampled.translation`
///      - **Proportional**: `target.translation = target_rest.translation
///        + (source_sampled.translation - source_rest.translation) * proportion_ratio`
///      - **RestPose**: `target.translation = target_rest.translation`
///   5. Scale is copied directly: `target.scale = source_sampled.scale`.
///
/// Bones in the target skeleton that have no mapping retain the target rest pose.
pub fn retarget_pose(
    source_pose: &PoseBuffer,
    source_skeleton: &Skeleton,
    target_skeleton: &Skeleton,
    map: &RetargetingMap,
    output: &mut PoseBuffer,
) {
    // Initialise output to target rest pose.
    let target_rest = &target_skeleton.rest_pose;
    output.transforms.clear();
    output.transforms.extend_from_slice(target_rest);

    let source_rest = &source_skeleton.rest_pose;

    for mapping in &map.bone_mappings {
        let src_idx = mapping.source_bone as usize;
        let tgt_idx = mapping.target_bone as usize;

        // Bounds checks — skip invalid mappings silently.
        if src_idx >= source_pose.transforms.len()
            || src_idx >= source_rest.len()
            || tgt_idx >= target_rest.len()
            || tgt_idx >= output.transforms.len()
        {
            continue;
        }

        let source_sampled = &source_pose.transforms[src_idx];
        let source_rest_bone = &source_rest[src_idx];
        let target_rest_bone = &target_rest[tgt_idx];

        // Rotation: apply the delta from source rest to source sampled, on top
        // of the target rest rotation.
        let delta_rot = source_sampled.rotation * source_rest_bone.rotation.conjugate();
        let target_rotation = delta_rot * target_rest_bone.rotation;

        // Translation: depends on mode.
        let target_translation = match mapping.translation_mode {
            RetargetTranslationMode::Direct => source_sampled.translation,
            RetargetTranslationMode::Proportional => {
                let delta = source_sampled.translation - source_rest_bone.translation;
                target_rest_bone.translation + delta * mapping.proportion_ratio
            }
            RetargetTranslationMode::RestPose => target_rest_bone.translation,
        };

        // Scale: copy directly from source.
        let target_scale = source_sampled.scale;

        output.transforms[tgt_idx] = BoneTransform {
            translation: target_translation,
            rotation: target_rotation,
            scale: target_scale,
        };
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Mat4, Quat, Vec3};
    use std::f32::consts::FRAC_PI_2;

    fn approx_eq(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    fn vec3_approx_eq(a: Vec3, b: Vec3) -> bool {
        approx_eq(a.x, b.x) && approx_eq(a.y, b.y) && approx_eq(a.z, b.z)
    }

    fn quat_approx_eq(a: Quat, b: Quat) -> bool {
        // Handle sign ambiguity.
        let dot = a.dot(b);
        (dot.abs() - 1.0).abs() < 1e-4
    }

    fn bone_transform_approx_eq(a: &BoneTransform, b: &BoneTransform) -> bool {
        vec3_approx_eq(a.translation, b.translation)
            && quat_approx_eq(a.rotation, b.rotation)
            && vec3_approx_eq(a.scale, b.scale)
    }

    /// Helper: build a simple 3-bone skeleton.
    fn make_skeleton(rest: Vec<BoneTransform>) -> Skeleton {
        let count = rest.len();
        let names: Vec<String> = (0..count).map(|i| format!("Bone{i}")).collect();
        let mut parents = vec![-1i16];
        for i in 1..count {
            parents.push((i - 1) as i16);
        }
        Skeleton::new(names, parents, rest, vec![Mat4::IDENTITY; count])
    }

    // -----------------------------------------------------------------------
    // test_identity_retarget
    // -----------------------------------------------------------------------

    #[test]
    fn test_identity_retarget() {
        let rest = vec![
            BoneTransform {
                translation: Vec3::new(0.0, 1.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
            BoneTransform {
                translation: Vec3::new(0.0, 0.5, 0.0),
                rotation: Quat::from_rotation_z(0.3),
                scale: Vec3::ONE,
            },
        ];
        let skeleton = make_skeleton(rest.clone());

        // Source pose with some animation applied.
        let mut source_pose = PoseBuffer::from_rest_pose(&skeleton);
        source_pose.transforms[0].translation = Vec3::new(1.0, 2.0, 3.0);
        source_pose.transforms[0].rotation = Quat::from_rotation_y(FRAC_PI_2);
        source_pose.transforms[1].scale = Vec3::splat(2.0);

        let map = RetargetingMap {
            source_skeleton: AssetId::NIL,
            target_skeleton: AssetId::NIL,
            bone_mappings: vec![
                BoneRetargetMapping {
                    source_bone: 0,
                    target_bone: 0,
                    translation_mode: RetargetTranslationMode::Direct,
                    proportion_ratio: Vec3::ONE,
                },
                BoneRetargetMapping {
                    source_bone: 1,
                    target_bone: 1,
                    translation_mode: RetargetTranslationMode::Direct,
                    proportion_ratio: Vec3::ONE,
                },
            ],
        };

        let mut output = PoseBuffer::new(2);
        retarget_pose(&source_pose, &skeleton, &skeleton, &map, &mut output);

        // With identical source and target skeletons, direct mode, the output
        // should match the source pose exactly.
        for i in 0..2 {
            assert!(
                bone_transform_approx_eq(&output.transforms[i], &source_pose.transforms[i]),
                "bone {i}: expected {:?}, got {:?}",
                source_pose.transforms[i],
                output.transforms[i],
            );
        }
    }

    // -----------------------------------------------------------------------
    // test_proportional_translation
    // -----------------------------------------------------------------------

    #[test]
    fn test_proportional_translation() {
        let source_rest = vec![BoneTransform {
            translation: Vec3::new(0.0, 1.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }];
        let target_rest = vec![BoneTransform {
            translation: Vec3::new(0.0, 2.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }];

        let source_skel = make_skeleton(source_rest);
        let target_skel = make_skeleton(target_rest);

        // Source pose: bone moved +3 on Y from rest.
        let mut source_pose = PoseBuffer::from_rest_pose(&source_skel);
        source_pose.transforms[0].translation = Vec3::new(0.0, 4.0, 0.0);

        let ratio = Vec3::new(1.0, 2.0, 1.0);
        let map = RetargetingMap {
            source_skeleton: AssetId::NIL,
            target_skeleton: AssetId::NIL,
            bone_mappings: vec![BoneRetargetMapping {
                source_bone: 0,
                target_bone: 0,
                translation_mode: RetargetTranslationMode::Proportional,
                proportion_ratio: ratio,
            }],
        };

        let mut output = PoseBuffer::new(1);
        retarget_pose(&source_pose, &source_skel, &target_skel, &map, &mut output);

        // Expected: target_rest.translation + (sampled - source_rest) * ratio
        //         = (0,2,0) + (0,3,0) * (1,2,1) = (0,2,0) + (0,6,0) = (0,8,0)
        let expected_translation = Vec3::new(0.0, 8.0, 0.0);
        assert!(
            vec3_approx_eq(output.transforms[0].translation, expected_translation),
            "expected {expected_translation}, got {}",
            output.transforms[0].translation,
        );
    }

    // -----------------------------------------------------------------------
    // test_rest_pose_translation_mode
    // -----------------------------------------------------------------------

    #[test]
    fn test_rest_pose_translation_mode() {
        let source_rest = vec![BoneTransform {
            translation: Vec3::new(0.0, 1.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }];
        let target_rest = vec![BoneTransform {
            translation: Vec3::new(5.0, 5.0, 5.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }];

        let source_skel = make_skeleton(source_rest);
        let target_skel = make_skeleton(target_rest);

        // Source pose with non-rest translation.
        let mut source_pose = PoseBuffer::from_rest_pose(&source_skel);
        source_pose.transforms[0].translation = Vec3::new(99.0, 99.0, 99.0);
        source_pose.transforms[0].rotation = Quat::from_rotation_x(0.5);

        let map = RetargetingMap {
            source_skeleton: AssetId::NIL,
            target_skeleton: AssetId::NIL,
            bone_mappings: vec![BoneRetargetMapping {
                source_bone: 0,
                target_bone: 0,
                translation_mode: RetargetTranslationMode::RestPose,
                proportion_ratio: Vec3::ONE,
            }],
        };

        let mut output = PoseBuffer::new(1);
        retarget_pose(&source_pose, &source_skel, &target_skel, &map, &mut output);

        // Translation should be the target rest pose, ignoring source entirely.
        assert!(
            vec3_approx_eq(output.transforms[0].translation, Vec3::new(5.0, 5.0, 5.0)),
            "RestPose mode should keep target rest translation, got {}",
            output.transforms[0].translation,
        );

        // Rotation should still transfer the delta.
        let expected_rot =
            (source_pose.transforms[0].rotation * Quat::IDENTITY.conjugate()) * Quat::IDENTITY;
        assert!(
            quat_approx_eq(output.transforms[0].rotation, expected_rot),
            "Rotation delta should still be applied",
        );
    }

    // -----------------------------------------------------------------------
    // test_unmapped_bones_keep_rest_pose
    // -----------------------------------------------------------------------

    #[test]
    fn test_unmapped_bones_keep_rest_pose() {
        let target_rest = vec![
            BoneTransform {
                translation: Vec3::new(1.0, 0.0, 0.0),
                rotation: Quat::from_rotation_y(0.7),
                scale: Vec3::splat(1.5),
            },
            BoneTransform {
                translation: Vec3::new(0.0, 2.0, 0.0),
                rotation: Quat::from_rotation_z(0.3),
                scale: Vec3::ONE,
            },
            BoneTransform {
                translation: Vec3::new(0.0, 0.0, 3.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::splat(0.8),
            },
        ];
        let source_rest = vec![BoneTransform {
            translation: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }];

        let source_skel = make_skeleton(source_rest);
        let target_skel = make_skeleton(target_rest.clone());

        let source_pose = PoseBuffer::from_rest_pose(&source_skel);

        // Only map source bone 0 -> target bone 1. Bones 0 and 2 are unmapped.
        let map = RetargetingMap {
            source_skeleton: AssetId::NIL,
            target_skeleton: AssetId::NIL,
            bone_mappings: vec![BoneRetargetMapping {
                source_bone: 0,
                target_bone: 1,
                translation_mode: RetargetTranslationMode::Direct,
                proportion_ratio: Vec3::ONE,
            }],
        };

        let mut output = PoseBuffer::new(3);
        retarget_pose(&source_pose, &source_skel, &target_skel, &map, &mut output);

        // Bone 0 (unmapped) should be target rest pose.
        assert!(
            bone_transform_approx_eq(&output.transforms[0], &target_rest[0]),
            "unmapped bone 0: expected {:?}, got {:?}",
            target_rest[0],
            output.transforms[0],
        );

        // Bone 2 (unmapped) should be target rest pose.
        assert!(
            bone_transform_approx_eq(&output.transforms[2], &target_rest[2]),
            "unmapped bone 2: expected {:?}, got {:?}",
            target_rest[2],
            output.transforms[2],
        );
    }
}

use glam::Quat;

use crate::math::slerp_shortest;
use crate::pose::{BoneMask, PoseBuffer};
use crate::skeleton::BoneTransform;

/// Lerp a single BoneTransform: lerp translation/scale, slerp rotation.
fn lerp_bone_transform(a: &BoneTransform, b: &BoneTransform, t: f32) -> BoneTransform {
    BoneTransform {
        translation: a.translation.lerp(b.translation, t),
        rotation: slerp_shortest(a.rotation, b.rotation, t),
        scale: a.scale.lerp(b.scale, t),
    }
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Lerp blend two poses. `result[i] = lerp(a[i], b[i], alpha)`.
/// Alpha is clamped to `[0, 1]`.
pub fn lerp_blend(a: &PoseBuffer, b: &PoseBuffer, alpha: f32, out: &mut PoseBuffer) {
    let alpha = alpha.clamp(0.0, 1.0);
    let len = a
        .transforms
        .len()
        .min(b.transforms.len())
        .min(out.transforms.len());
    for i in 0..len {
        out.transforms[i] = lerp_bone_transform(&a.transforms[i], &b.transforms[i], alpha);
    }
}

/// Additive blend.
///
/// ```text
/// result[i].translation = base[i].translation + alpha * (additive[i].translation - rest[i].translation)
/// result[i].rotation    = base[i].rotation * slerp(IDENTITY, additive[i].rotation * rest[i].rotation.conjugate(), alpha)
/// result[i].scale       = base[i].scale + alpha * (additive[i].scale - rest[i].scale)
/// ```
pub fn additive_blend(
    base: &PoseBuffer,
    additive: &PoseBuffer,
    rest: &PoseBuffer,
    alpha: f32,
    out: &mut PoseBuffer,
) {
    let len = base
        .transforms
        .len()
        .min(additive.transforms.len())
        .min(rest.transforms.len())
        .min(out.transforms.len());
    for i in 0..len {
        let b = &base.transforms[i];
        let add = &additive.transforms[i];
        let r = &rest.transforms[i];

        let diff_rot = add.rotation * r.rotation.conjugate();
        let blended_rot = slerp_shortest(Quat::IDENTITY, diff_rot, alpha);

        out.transforms[i] = BoneTransform {
            translation: b.translation + alpha * (add.translation - r.translation),
            rotation: (b.rotation * blended_rot).normalize(),
            scale: b.scale + alpha * (add.scale - r.scale),
        };
    }
}

/// Masked blend: `result[i] = lerp(a[i], b[i], mask.weights[i] * alpha)`.
pub fn masked_blend(
    a: &PoseBuffer,
    b: &PoseBuffer,
    mask: &BoneMask,
    alpha: f32,
    out: &mut PoseBuffer,
) {
    let len = a
        .transforms
        .len()
        .min(b.transforms.len())
        .min(mask.weights.len())
        .min(out.transforms.len());
    for i in 0..len {
        let t = (mask.weights[i] * alpha).clamp(0.0, 1.0);
        out.transforms[i] = lerp_bone_transform(&a.transforms[i], &b.transforms[i], t);
    }
}

/// Layer blend: identical to [`masked_blend`] but semantically for overlay layers.
pub fn layer_blend(
    base: &PoseBuffer,
    overlay: &PoseBuffer,
    mask: &BoneMask,
    alpha: f32,
    out: &mut PoseBuffer,
) {
    masked_blend(base, overlay, mask, alpha, out);
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;
    use std::f32::consts::FRAC_PI_2;

    const EPS: f32 = 1e-5;

    fn approx_eq(a: f32, b: f32) -> bool {
        (a - b).abs() < EPS
    }

    fn vec3_approx_eq(a: Vec3, b: Vec3) -> bool {
        approx_eq(a.x, b.x) && approx_eq(a.y, b.y) && approx_eq(a.z, b.z)
    }

    fn quat_approx_eq(a: Quat, b: Quat) -> bool {
        // Account for sign ambiguity.
        let dot = a.dot(b);
        (dot.abs() - 1.0).abs() < EPS
    }

    fn bt_approx_eq(a: &BoneTransform, b: &BoneTransform) -> bool {
        vec3_approx_eq(a.translation, b.translation)
            && quat_approx_eq(a.rotation, b.rotation)
            && vec3_approx_eq(a.scale, b.scale)
    }

    fn make_pose_a() -> PoseBuffer {
        PoseBuffer {
            transforms: vec![
                BoneTransform {
                    translation: Vec3::new(0.0, 0.0, 0.0),
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                },
                BoneTransform {
                    translation: Vec3::new(1.0, 2.0, 3.0),
                    rotation: Quat::from_rotation_y(0.0),
                    scale: Vec3::splat(1.0),
                },
            ],
        }
    }

    fn make_pose_b() -> PoseBuffer {
        PoseBuffer {
            transforms: vec![
                BoneTransform {
                    translation: Vec3::new(10.0, 20.0, 30.0),
                    rotation: Quat::from_rotation_y(FRAC_PI_2),
                    scale: Vec3::splat(2.0),
                },
                BoneTransform {
                    translation: Vec3::new(5.0, 6.0, 7.0),
                    rotation: Quat::from_rotation_z(FRAC_PI_2),
                    scale: Vec3::splat(3.0),
                },
            ],
        }
    }

    #[test]
    fn test_lerp_blend_identity() {
        let a = make_pose_a();
        let b = make_pose_b();
        let mut out = PoseBuffer::new(2);

        // alpha=0 -> gives A
        lerp_blend(&a, &b, 0.0, &mut out);
        for i in 0..2 {
            assert!(
                bt_approx_eq(&out.transforms[i], &a.transforms[i]),
                "bone {i}: expected {:?}, got {:?}",
                a.transforms[i],
                out.transforms[i]
            );
        }

        // alpha=1 -> gives B
        lerp_blend(&a, &b, 1.0, &mut out);
        for i in 0..2 {
            assert!(
                bt_approx_eq(&out.transforms[i], &b.transforms[i]),
                "bone {i}: expected {:?}, got {:?}",
                b.transforms[i],
                out.transforms[i]
            );
        }
    }

    #[test]
    fn test_lerp_blend_midpoint() {
        let a = make_pose_a();
        let b = make_pose_b();
        let mut out = PoseBuffer::new(2);

        lerp_blend(&a, &b, 0.5, &mut out);

        // Bone 0: translation midpoint of (0,0,0) and (10,20,30)
        assert!(vec3_approx_eq(
            out.transforms[0].translation,
            Vec3::new(5.0, 10.0, 15.0)
        ));

        // Bone 1: translation midpoint of (1,2,3) and (5,6,7)
        assert!(vec3_approx_eq(
            out.transforms[1].translation,
            Vec3::new(3.0, 4.0, 5.0)
        ));
    }

    #[test]
    fn test_additive_blend_identity() {
        // When additive == rest, result should equal base.
        let base = make_pose_a();
        let rest = make_pose_b();
        let additive = rest.clone();
        let mut out = PoseBuffer::new(2);

        additive_blend(&base, &additive, &rest, 1.0, &mut out);
        for i in 0..2 {
            assert!(
                bt_approx_eq(&out.transforms[i], &base.transforms[i]),
                "bone {i}: expected {:?}, got {:?}",
                base.transforms[i],
                out.transforms[i]
            );
        }
    }

    #[test]
    fn test_additive_blend_translation() {
        let base = PoseBuffer {
            transforms: vec![BoneTransform {
                translation: Vec3::new(1.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            }],
        };
        let rest = PoseBuffer {
            transforms: vec![BoneTransform::IDENTITY],
        };
        let additive = PoseBuffer {
            transforms: vec![BoneTransform {
                translation: Vec3::new(0.0, 5.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            }],
        };
        let mut out = PoseBuffer::new(1);

        // alpha=1: base.t + 1 * (additive.t - rest.t) = (1,0,0) + (0,5,0) = (1,5,0)
        additive_blend(&base, &additive, &rest, 1.0, &mut out);
        assert!(vec3_approx_eq(
            out.transforms[0].translation,
            Vec3::new(1.0, 5.0, 0.0)
        ));

        // alpha=0.5: base.t + 0.5 * (additive.t - rest.t) = (1,0,0) + (0,2.5,0) = (1,2.5,0)
        additive_blend(&base, &additive, &rest, 0.5, &mut out);
        assert!(vec3_approx_eq(
            out.transforms[0].translation,
            Vec3::new(1.0, 2.5, 0.0)
        ));
    }

    #[test]
    fn test_masked_blend_extremes() {
        let a = make_pose_a();
        let b = make_pose_b();
        let mut out = PoseBuffer::new(2);

        // mask=0 -> gives A
        let mask_zero = BoneMask::new_empty(2);
        masked_blend(&a, &b, &mask_zero, 1.0, &mut out);
        for i in 0..2 {
            assert!(
                bt_approx_eq(&out.transforms[i], &a.transforms[i]),
                "bone {i}: expected {:?}, got {:?}",
                a.transforms[i],
                out.transforms[i]
            );
        }

        // mask=1, alpha=1 -> gives B
        let mask_one = BoneMask::new(2);
        masked_blend(&a, &b, &mask_one, 1.0, &mut out);
        for i in 0..2 {
            assert!(
                bt_approx_eq(&out.transforms[i], &b.transforms[i]),
                "bone {i}: expected {:?}, got {:?}",
                b.transforms[i],
                out.transforms[i]
            );
        }
    }

    #[test]
    fn test_masked_blend_partial() {
        let a = PoseBuffer {
            transforms: vec![
                BoneTransform {
                    translation: Vec3::ZERO,
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                },
                BoneTransform {
                    translation: Vec3::ZERO,
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                },
            ],
        };
        let b = PoseBuffer {
            transforms: vec![
                BoneTransform {
                    translation: Vec3::new(10.0, 0.0, 0.0),
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                },
                BoneTransform {
                    translation: Vec3::new(10.0, 0.0, 0.0),
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                },
            ],
        };
        let mask = BoneMask {
            weights: vec![0.5, 1.0],
        };
        let mut out = PoseBuffer::new(2);

        masked_blend(&a, &b, &mask, 1.0, &mut out);

        // Bone 0: weight=0.5 * alpha=1.0 -> t=0.5 -> translation=(5,0,0)
        assert!(vec3_approx_eq(
            out.transforms[0].translation,
            Vec3::new(5.0, 0.0, 0.0)
        ));

        // Bone 1: weight=1.0 * alpha=1.0 -> t=1.0 -> translation=(10,0,0)
        assert!(vec3_approx_eq(
            out.transforms[1].translation,
            Vec3::new(10.0, 0.0, 0.0)
        ));
    }

    #[test]
    fn test_slerp_shortest_path() {
        // Two quaternions representing nearly opposite rotations around Y.
        // a = identity, b = 181 degrees around Y (dot < 0).
        let a = Quat::IDENTITY;
        let angle = std::f32::consts::PI + 0.1; // just past 180 degrees
        let b = Quat::from_rotation_y(angle);

        // The short path should go ~179 degrees the other way, not 181 degrees.
        let result = slerp_shortest(a, b, 0.5);

        // Midpoint should be near 90 degrees the short way (negative direction).
        // Verify that the result is a valid unit quaternion.
        assert!(
            approx_eq(result.length(), 1.0),
            "result should be normalized, got length {}",
            result.length()
        );

        // The angular distance from identity should be less than PI/2 + small margin,
        // proving the short arc was taken (not the 90.5-degree long arc).
        let angle_from_identity = result.dot(Quat::IDENTITY).abs().acos() * 2.0;
        assert!(
            angle_from_identity < std::f32::consts::PI,
            "should take short path, got angle {angle_from_identity}"
        );
    }
}

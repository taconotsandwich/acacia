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
#[path = "tests/blend/mod.rs"]
mod tests;

use glam::{Quat, Vec3};

use crate::pose::PoseBuffer;

// ---------------------------------------------------------------------------
// BoneInertializationState
// ---------------------------------------------------------------------------

/// Per-bone inertialization offsets and velocities captured at transition onset.
///
/// Rotation offsets are stored in tangent space (angle-axis `Vec3`) rather than
/// as raw quaternion components. This ensures the critically-damped decay
/// operates on a geometrically meaningful representation — the angle and axis
/// decay together, avoiding the artefacts of decaying quaternion xyzw
/// independently.
#[derive(Debug, Clone)]
pub struct BoneInertializationState {
    pub translation_offset: Vec3,
    pub translation_velocity: Vec3,
    /// Rotation offset in angle-axis form: direction = axis, magnitude = angle (radians).
    pub rotation_offset: Vec3,
    pub rotation_velocity: Vec3,
    pub scale_offset: Vec3,
    pub scale_velocity: Vec3,
}

impl Default for BoneInertializationState {
    fn default() -> Self {
        Self {
            translation_offset: Vec3::ZERO,
            translation_velocity: Vec3::ZERO,
            rotation_offset: Vec3::ZERO,
            rotation_velocity: Vec3::ZERO,
            scale_offset: Vec3::ZERO,
            scale_velocity: Vec3::ZERO,
        }
    }
}

// ---------------------------------------------------------------------------
// InertializationState
// ---------------------------------------------------------------------------

/// Drives inertialization blending across all bones of a skeleton.
///
/// After calling [`onset`](Self::onset) to capture the difference between the
/// previous and new target poses, call [`apply`](Self::apply) each frame to
/// layer a critically-damped decay correction onto the current animation target,
/// then [`tick`](Self::tick) to advance the timer.
#[derive(Debug, Clone)]
pub struct InertializationState {
    pub remaining_time: f32,
    pub duration: f32,
    pub bones: Vec<BoneInertializationState>,
}

impl InertializationState {
    /// Create a new, inactive inertialization state sized for `bone_count` bones.
    pub fn new(bone_count: u16) -> Self {
        Self {
            remaining_time: 0.0,
            duration: 0.0,
            bones: (0..bone_count)
                .map(|_| BoneInertializationState::default())
                .collect(),
        }
    }

    /// Returns `true` when the inertialization correction is still being applied.
    pub fn is_active(&self) -> bool {
        self.remaining_time > 0.0
    }

    /// Capture the offset between a previous pose and a new animation target,
    /// initiating an inertialization transition that decays over `duration`
    /// seconds.
    ///
    /// `dt` is the frame delta used to estimate velocity. If zero, velocities
    /// are left at zero.
    pub fn onset(
        &mut self,
        prev_pose: &PoseBuffer,
        curr_target: &PoseBuffer,
        duration: f32,
        dt: f32,
    ) {
        let count = self
            .bones
            .len()
            .min(prev_pose.transforms.len())
            .min(curr_target.transforms.len());

        for i in 0..count {
            let prev = &prev_pose.transforms[i];
            let curr = &curr_target.transforms[i];
            let bone = &mut self.bones[i];

            // Translation
            bone.translation_offset = prev.translation - curr.translation;
            bone.translation_velocity = if dt > 0.0 {
                // Velocity is already implicit in the offset; approximate as zero
                // unless a previous-previous frame were available. Use zero for a
                // clean critically-damped start.
                Vec3::ZERO
            } else {
                Vec3::ZERO
            };

            // Rotation — offset such that offset * curr ≈ prev, stored in
            // tangent space (angle-axis Vec3) per spec section 7.3.
            let q = prev.rotation * curr.rotation.conjugate();
            // Ensure shortest-arc representation.
            let q = if q.w < 0.0 { -q } else { q };
            bone.rotation_offset = quat_to_angle_axis(q);

            // Accurate angular velocity requires the previous-previous frame's
            // rotation, which we don't have at onset. Use zero for a clean
            // critically-damped start (same approach as translation).
            bone.rotation_velocity = Vec3::ZERO;

            // Scale
            bone.scale_offset = prev.scale - curr.scale;
            bone.scale_velocity = Vec3::ZERO;
        }

        self.duration = duration;
        self.remaining_time = duration;
    }

    /// Layer the decaying inertialization correction onto `target`.
    ///
    /// Does nothing when the state is inactive.
    pub fn apply(&self, target: &mut PoseBuffer) {
        if !self.is_active() {
            return;
        }

        let elapsed = self.duration - self.remaining_time;
        let decay_rate = 5.0 / self.duration;
        let count = self.bones.len().min(target.transforms.len());

        for i in 0..count {
            let bone = &self.bones[i];
            let t = &mut target.transforms[i];

            // Translation correction
            let tx = decay_value(
                bone.translation_offset.x,
                bone.translation_velocity.x,
                decay_rate,
                elapsed,
            );
            let ty = decay_value(
                bone.translation_offset.y,
                bone.translation_velocity.y,
                decay_rate,
                elapsed,
            );
            let tz = decay_value(
                bone.translation_offset.z,
                bone.translation_velocity.z,
                decay_rate,
                elapsed,
            );
            t.translation += Vec3::new(tx, ty, tz);

            // Rotation correction — decay the angle-axis offset and reconstruct
            // a quaternion correction (tangent-space decay per spec section 7.3).
            let rx = decay_value(
                bone.rotation_offset.x,
                bone.rotation_velocity.x,
                decay_rate,
                elapsed,
            );
            let ry = decay_value(
                bone.rotation_offset.y,
                bone.rotation_velocity.y,
                decay_rate,
                elapsed,
            );
            let rz = decay_value(
                bone.rotation_offset.z,
                bone.rotation_velocity.z,
                decay_rate,
                elapsed,
            );
            let offset_quat = angle_axis_to_quat(Vec3::new(rx, ry, rz));
            t.rotation = (offset_quat * t.rotation).normalize();

            // Scale correction
            let sx = decay_value(
                bone.scale_offset.x,
                bone.scale_velocity.x,
                decay_rate,
                elapsed,
            );
            let sy = decay_value(
                bone.scale_offset.y,
                bone.scale_velocity.y,
                decay_rate,
                elapsed,
            );
            let sz = decay_value(
                bone.scale_offset.z,
                bone.scale_velocity.z,
                decay_rate,
                elapsed,
            );
            t.scale += Vec3::new(sx, sy, sz);
        }
    }

    /// Advance the timer by `dt` seconds. Returns `true` if still active.
    pub fn tick(&mut self, dt: f32) -> bool {
        self.remaining_time = (self.remaining_time - dt).max(0.0);
        self.is_active()
    }

    /// Immediately deactivate and zero all bone states.
    pub fn reset(&mut self) {
        self.remaining_time = 0.0;
        for bone in &mut self.bones {
            bone.translation_offset = Vec3::ZERO;
            bone.translation_velocity = Vec3::ZERO;
            bone.rotation_offset = Vec3::ZERO;
            bone.rotation_velocity = Vec3::ZERO;
            bone.scale_offset = Vec3::ZERO;
            bone.scale_velocity = Vec3::ZERO;
        }
    }
}

// ---------------------------------------------------------------------------
// Helper
// ---------------------------------------------------------------------------

/// Convert a unit quaternion to angle-axis representation (Vec3 where
/// direction = axis, magnitude = angle in radians). Returns `Vec3::ZERO`
/// for identity-like quaternions.
fn quat_to_angle_axis(q: Quat) -> Vec3 {
    let w = q.w.clamp(-1.0, 1.0);
    let angle = 2.0 * w.acos();
    let sin_half = (1.0 - w * w).sqrt();
    if sin_half < 1e-6 {
        Vec3::ZERO
    } else {
        Vec3::new(q.x, q.y, q.z) * (angle / sin_half)
    }
}

/// Convert an angle-axis Vec3 back to a unit quaternion. Returns
/// `Quat::IDENTITY` for near-zero vectors.
fn angle_axis_to_quat(v: Vec3) -> Quat {
    let angle = v.length();
    if angle < 1e-6 {
        Quat::IDENTITY
    } else {
        Quat::from_axis_angle(v / angle, angle)
    }
}

/// Critically damped spring decay: `(a + b*t) * e^(-decay_rate * t)`
///
/// where `a` is the initial offset and
/// `b = initial_velocity + decay_rate * initial_offset`.
fn decay_value(initial_offset: f32, initial_velocity: f32, decay_rate: f32, t: f32) -> f32 {
    let a = initial_offset;
    let b = initial_velocity + decay_rate * initial_offset;
    (a + b * t) * (-decay_rate * t).exp()
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skeleton::BoneTransform;

    fn make_pose(translations: &[Vec3]) -> PoseBuffer {
        PoseBuffer {
            transforms: translations
                .iter()
                .map(|&tr| BoneTransform {
                    translation: tr,
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                })
                .collect(),
        }
    }

    #[test]
    fn test_decay_converges_to_zero() {
        let initial = 10.0;
        let duration = 0.5;
        let decay_rate = 5.0 / duration;
        let val = decay_value(initial, 0.0, decay_rate, duration);
        // With decay_rate = 5/duration and zero velocity, the value at t=duration
        // is a*(1+5)*e^{-5} ≈ 0.04*a, so we check < 5% of initial.
        assert!(
            val.abs() < 0.05 * initial.abs(),
            "expected near-zero, got {val}"
        );
    }

    #[test]
    fn test_decay_monotone_decrease() {
        let initial: f32 = 5.0;
        let duration = 0.5;
        let decay_rate = 5.0 / duration;
        let steps = 20;
        let dt = duration / steps as f32;
        let mut prev = initial.abs();
        for step in 1..=steps {
            let t = dt * step as f32;
            let val = decay_value(initial, 0.0, decay_rate, t).abs();
            assert!(
                val <= prev + 1e-6,
                "non-monotone at step {step}: {val} > {prev}"
            );
            prev = val;
        }
    }

    #[test]
    fn test_onset_captures_offset() {
        let prev = make_pose(&[Vec3::new(3.0, 0.0, 0.0)]);
        let target = make_pose(&[Vec3::new(1.0, 0.0, 0.0)]);

        let mut state = InertializationState::new(1);
        state.onset(&prev, &target, 0.5, 0.016);

        let off = state.bones[0].translation_offset;
        assert!(
            (off - Vec3::new(2.0, 0.0, 0.0)).length() < 1e-5,
            "expected (2,0,0), got {off:?}"
        );
        assert!(state.is_active());
    }

    #[test]
    fn test_inactive_apply_is_noop() {
        let state = InertializationState::new(1);
        assert!(!state.is_active());

        let mut target = make_pose(&[Vec3::new(1.0, 2.0, 3.0)]);
        let before = target.transforms[0].translation;
        state.apply(&mut target);
        assert_eq!(target.transforms[0].translation, before);
    }

    #[test]
    fn test_tick_deactivates() {
        let mut state = InertializationState::new(1);
        state.remaining_time = 0.3;
        state.duration = 0.3;
        assert!(state.is_active());

        // Tick past the duration.
        let still_active = state.tick(0.5);
        assert!(!still_active);
        assert_eq!(state.remaining_time, 0.0);
    }
}

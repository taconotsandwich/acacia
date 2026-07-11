// Batch 2: AnimationClip3D, BoneTrack, LoopMode, AdditiveMode

use serde::{Deserialize, Serialize};

use crate::curve::AnimationCurve;
use crate::morph::MorphTrack;
use crate::pose::PoseBuffer;
use crate::skeleton::{BoneTransform, Skeleton};
use crate::sync::SyncMarker;
use crate::tags::AnimationTag;

use acacia_core::AssetId;
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use glam::{Quat, Vec3};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LoopMode {
    Once,
    Loop,
    PingPong,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum AdditiveReference {
    BindPose,
    FirstFrame {
        pose: Vec<BoneTransform>,
    },
    AnimationRef {
        source_clip: AssetId,
        sample_time: f32,
        pose: Vec<BoneTransform>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum AdditiveMode {
    Normal,
    Additive { reference: AdditiveReference },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoneTrack {
    pub bone_index: u16,
    pub translations: AnimationCurve<Vec3>,
    pub rotations: AnimationCurve<Quat>,
    pub scales: AnimationCurve<Vec3>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RootMotionTrack {
    pub translations: AnimationCurve<Vec3>,
    pub rotations: AnimationCurve<Quat>,
}

impl RootMotionTrack {
    /// Compute the translation and rotation delta between two times.
    ///
    /// For simple forward playback (`prev_time < curr_time` within the same loop
    /// iteration), this returns the relative transform
    /// `inverse(root(prev_time)) * root(curr_time)`.
    ///
    /// When the playback crosses a loop boundary (`curr_time < prev_time` in
    /// `LoopMode::Loop`), the delta is accumulated across the boundary using the
    /// cumulative values at the start and end of the clip.
    pub fn compute_delta(
        &self,
        prev_time: f32,
        curr_time: f32,
        duration: f32,
        loop_mode: LoopMode,
    ) -> (Vec3, Quat) {
        if duration <= 0.0 {
            return (Vec3::ZERO, Quat::IDENTITY);
        }

        let prev = RootMotionTransform {
            translation: self.translations.sample(prev_time),
            rotation: self.rotations.sample(prev_time),
        };

        // Check for loop boundary crossing.
        if loop_mode == LoopMode::Loop && curr_time < prev_time {
            // Accumulate: prev_time -> end, then start -> curr_time.
            let end = RootMotionTransform {
                translation: self.translations.sample(duration),
                rotation: self.rotations.sample(duration),
            };
            let start = RootMotionTransform {
                translation: self.translations.sample(0.0),
                rotation: self.rotations.sample(0.0),
            };
            let curr = RootMotionTransform {
                translation: self.translations.sample(curr_time),
                rotation: self.rotations.sample(curr_time),
            };

            let delta = prev.inverse().then(end).then(start.inverse().then(curr));
            (delta.translation, delta.rotation)
        } else {
            let curr = RootMotionTransform {
                translation: self.translations.sample(curr_time),
                rotation: self.rotations.sample(curr_time),
            };

            let delta = prev.inverse().then(curr);
            (delta.translation, delta.rotation)
        }
    }

    /// Compute loop-mode root motion from raw cursor times.
    ///
    /// Unlike [`compute_delta`], this preserves whole-loop displacement when
    /// both wrapped times are identical, such as `0.0 -> duration`.
    pub fn compute_delta_raw_loop(
        &self,
        prev_raw_time: f32,
        curr_raw_time: f32,
        duration: f32,
    ) -> (Vec3, Quat) {
        if duration <= 0.0 {
            return (Vec3::ZERO, Quat::IDENTITY);
        }

        let prev = self.cumulative_loop_motion(prev_raw_time, duration);
        let curr = self.cumulative_loop_motion(curr_raw_time, duration);
        let delta = prev.inverse().then(curr);
        (delta.translation, delta.rotation)
    }

    fn cumulative_loop_motion(&self, raw_time: f32, duration: f32) -> RootMotionTransform {
        let cycles = (raw_time / duration).floor() as i64;
        let wrapped = raw_time - cycles as f32 * duration;

        let start = RootMotionTransform {
            translation: self.translations.sample(0.0),
            rotation: self.rotations.sample(0.0),
        };
        let end = RootMotionTransform {
            translation: self.translations.sample(duration),
            rotation: self.rotations.sample(duration),
        };
        let wrapped_sample = RootMotionTransform {
            translation: self.translations.sample(wrapped),
            rotation: self.rotations.sample(wrapped),
        };

        let loop_motion = start.inverse().then(end);
        let local = start.inverse().then(wrapped_sample);
        let repeated_loop = repeat_transform(loop_motion.translation, loop_motion.rotation, cycles);
        repeated_loop.then(local)
    }
}

#[derive(Clone, Copy)]
struct RootMotionTransform {
    translation: Vec3,
    rotation: Quat,
}

impl RootMotionTransform {
    fn identity() -> Self {
        Self {
            translation: Vec3::ZERO,
            rotation: Quat::IDENTITY,
        }
    }

    fn inverse(self) -> Self {
        let rotation = self.rotation.conjugate();
        Self {
            translation: rotation * -self.translation,
            rotation,
        }
    }

    fn then(self, next: Self) -> Self {
        Self {
            translation: self.translation + self.rotation * next.translation,
            rotation: (self.rotation * next.rotation).normalize(),
        }
    }
}

fn repeat_transform(translation: Vec3, rotation: Quat, count: i64) -> RootMotionTransform {
    let transform = RootMotionTransform {
        translation,
        rotation,
    };
    if count < 0 {
        return repeat_transform_positive(transform.inverse(), count.unsigned_abs());
    }
    repeat_transform_positive(transform, count as u64)
}

fn repeat_transform_positive(transform: RootMotionTransform, count: u64) -> RootMotionTransform {
    let mut base = transform;
    let mut out = RootMotionTransform::identity();
    let mut remaining = count;
    while remaining > 0 {
        if remaining & 1 == 1 {
            out = out.then(base);
        }
        remaining >>= 1;
        if remaining > 0 {
            base = base.then(base);
        }
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimationClip3D {
    pub skeleton_id: AssetId,
    pub duration: f32,
    pub sample_rate: f32,
    pub tracks: Vec<BoneTrack>,
    pub morph_tracks: Vec<MorphTrack>,
    pub tags: Vec<AnimationTag>,
    pub sync_markers: Vec<SyncMarker>,
    pub root_motion: Option<RootMotionTrack>,
    pub additive: AdditiveMode,
    pub loop_mode: LoopMode,
}

impl acacia_core::Resource for AnimationClip3D {}
impl acacia_core::Asset for AnimationClip3D {}

pub struct AnimationClip3DLoader;

impl AssetLoader for AnimationClip3DLoader {
    type Asset = AnimationClip3D;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<AnimationClip3D, AssetError> {
        bincode::deserialize(bytes).map_err(|err| AssetError::Deserialize(err.to_string()))
    }

    fn extensions(&self) -> &[&str] {
        &["animclip"]
    }
}

impl AnimationClip3D {
    /// Create a new empty animation clip.
    ///
    /// The clip starts with no tracks, no tags, `AdditiveMode::Normal`, and
    /// `LoopMode::Once`.
    pub fn new(skeleton_id: AssetId, duration: f32, sample_rate: f32) -> Self {
        Self {
            skeleton_id,
            duration,
            sample_rate,
            tracks: Vec::new(),
            morph_tracks: Vec::new(),
            tags: Vec::new(),
            sync_markers: Vec::new(),
            root_motion: None,
            additive: AdditiveMode::Normal,
            loop_mode: LoopMode::Once,
        }
    }

    /// Map a raw playback time into the valid `[0, duration]` range according
    /// to the clip's [`LoopMode`].
    ///
    /// - **Once**: clamps to `[0, duration]`.
    /// - **Loop**: wraps with modulo (handles negative times).
    /// - **PingPong**: ping-pongs between `0` and `duration`.
    pub fn wrap_time(&self, time: f32) -> f32 {
        if self.duration <= 0.0 {
            return 0.0;
        }

        match self.loop_mode {
            LoopMode::Once => time.clamp(0.0, self.duration),
            LoopMode::Loop => {
                let t = time % self.duration;
                // Rust's `%` preserves sign, so fix negative results.
                if t < 0.0 {
                    t + self.duration
                } else {
                    t
                }
            }
            LoopMode::PingPong => {
                // Map time into [0, 2*duration) cycle, then reflect the second half.
                let cycle = 2.0 * self.duration;
                let mut t = time % cycle;
                if t < 0.0 {
                    t += cycle;
                }
                if t <= self.duration {
                    t
                } else {
                    cycle - t
                }
            }
        }
    }

    /// Sample all bone tracks at the given `time` and write results into
    /// `output`.
    ///
    /// The time is first wrapped according to the clip's [`LoopMode`]. For each
    /// [`BoneTrack`], the translation, rotation, and scale curves are sampled
    /// and written to `output.transforms[bone_index]`. Bones without a
    /// corresponding track are left unchanged, allowing callers to pre-fill the
    /// buffer with a rest pose or a previous layer's output.
    pub fn sample(&self, time: f32, skeleton: &Skeleton, output: &mut PoseBuffer) {
        let t = self.wrap_time(time);

        for track in &self.tracks {
            let idx = track.bone_index as usize;
            if idx >= output.transforms.len() {
                continue;
            }

            let transform = &mut output.transforms[idx];
            let rest = skeleton.rest_pose.get(idx).copied().unwrap_or(*transform);
            transform.translation = if track.translations.keyframes.is_empty() {
                rest.translation
            } else {
                track.translations.sample(t)
            };
            transform.rotation = if track.rotations.keyframes.is_empty() {
                rest.rotation
            } else {
                track.rotations.sample(t)
            };
            transform.scale = if track.scales.keyframes.is_empty() {
                rest.scale
            } else {
                track.scales.sample(t)
            };
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curve::{InterpolationMode, Keyframe};
    use glam::Mat4;

    fn kf<T: Serialize>(time: f32, value: T) -> Keyframe<T> {
        Keyframe { time, value }
    }

    fn make_skeleton(bone_count: u16) -> Skeleton {
        Skeleton::new(
            (0..bone_count).map(|i| format!("bone_{i}")).collect(),
            (0..bone_count as i16)
                .map(|i| if i == 0 { -1 } else { 0 })
                .collect(),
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
        clip.tracks.push(BoneTrack {
            bone_index: 0,
            translations: AnimationCurve::new(
                vec![kf(0.0, Vec3::ZERO), kf(1.0, Vec3::new(5.0, 0.0, 0.0))],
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

        clip.sample(0.5, &skel, &mut output);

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
        clip.tracks.push(BoneTrack {
            bone_index: 0,
            translations: AnimationCurve::new(
                vec![
                    kf(0.0, Vec3::new(1.0, 2.0, 3.0)),
                    kf(1.0, Vec3::new(5.0, 2.0, 3.0)),
                ],
                InterpolationMode::Linear,
            ),
            rotations: AnimationCurve::new(Vec::new(), InterpolationMode::Linear),
            scales: AnimationCurve::new(Vec::new(), InterpolationMode::Linear),
        });

        clip.sample(0.5, &skel, &mut output);

        assert_eq!(output.transforms[0].translation, Vec3::new(3.0, 2.0, 3.0));
        assert_eq!(output.transforms[0].rotation, rest_rotation);
        assert_eq!(output.transforms[0].scale, rest_scale);
    }

    #[test]
    fn test_animation_clip_loader_round_trip() {
        let mut clip = make_clip(1.0, LoopMode::Once);
        clip.tracks.push(BoneTrack {
            bone_index: 0,
            translations: AnimationCurve::new(
                vec![kf(0.0, Vec3::ZERO), kf(1.0, Vec3::new(2.0, 0.0, 0.0))],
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
        let bytes = bincode::serialize(&clip).expect("serialize clip");

        let loader = AnimationClip3DLoader;
        let mut ctx = LoadContext::new(AssetId::new());
        let loaded = loader.load(&bytes, &mut ctx).expect("load clip");

        assert_eq!(loaded.skeleton_id, clip.skeleton_id);
        assert_eq!(loaded.duration, clip.duration);
        assert_eq!(loaded.sample_rate, clip.sample_rate);
        assert_eq!(loaded.tracks.len(), 1);
        assert_eq!(loaded.tracks[0].bone_index, 0);
    }

    // -----------------------------------------------------------------------
    // root motion tests
    // -----------------------------------------------------------------------

    #[test]
    fn test_root_motion_delta() {
        let root_motion = RootMotionTrack {
            translations: AnimationCurve::new(
                vec![
                    kf(0.0, Vec3::ZERO),
                    kf(1.0, Vec3::new(2.0, 0.0, 0.0)),
                    kf(2.0, Vec3::new(4.0, 0.0, 0.0)),
                ],
                InterpolationMode::Linear,
            ),
            rotations: AnimationCurve::new(
                vec![kf(0.0, Quat::IDENTITY), kf(2.0, Quat::IDENTITY)],
                InterpolationMode::Linear,
            ),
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
            translations: AnimationCurve::new(
                vec![kf(0.0, Vec3::ZERO), kf(2.0, Vec3::new(4.0, 0.0, 0.0))],
                InterpolationMode::Linear,
            ),
            rotations: AnimationCurve::new(
                vec![kf(0.0, Quat::IDENTITY), kf(2.0, Quat::IDENTITY)],
                InterpolationMode::Linear,
            ),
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
            translations: AnimationCurve::new(
                vec![kf(0.0, Vec3::ZERO), kf(1.0, Vec3::new(1.0, 0.0, 0.0))],
                InterpolationMode::Linear,
            ),
            rotations: AnimationCurve::new(
                vec![kf(0.0, Quat::IDENTITY), kf(1.0, Quat::IDENTITY)],
                InterpolationMode::Linear,
            ),
        };

        let (translation, rotation) = root_motion.compute_delta_raw_loop(0.0, 1.0, 1.0);

        assert!((translation.x - 1.0).abs() < 1e-5);
        assert!(rotation.dot(Quat::IDENTITY).abs() > 0.999);
    }

    #[test]
    fn test_root_motion_delta_raw_reverse_loop() {
        let root_motion = RootMotionTrack {
            translations: AnimationCurve::new(
                vec![kf(0.0, Vec3::ZERO), kf(1.0, Vec3::new(1.0, 0.0, 0.0))],
                InterpolationMode::Linear,
            ),
            rotations: AnimationCurve::new(
                vec![kf(0.0, Quat::IDENTITY), kf(1.0, Quat::IDENTITY)],
                InterpolationMode::Linear,
            ),
        };

        let (translation, rotation) = root_motion.compute_delta_raw_loop(0.5, 0.25, 1.0);

        assert!((translation.x + 0.25).abs() < 1e-5);
        assert!(rotation.dot(Quat::IDENTITY).abs() > 0.999);
    }

    #[test]
    fn test_root_motion_delta_raw_composes_rotated_loop_translation() {
        let root_motion = RootMotionTrack {
            translations: AnimationCurve::new(
                vec![kf(0.0, Vec3::ZERO), kf(1.0, Vec3::new(1.0, 0.0, 0.0))],
                InterpolationMode::Linear,
            ),
            rotations: AnimationCurve::new(
                vec![
                    kf(0.0, Quat::IDENTITY),
                    kf(1.0, Quat::from_rotation_y(std::f32::consts::PI)),
                ],
                InterpolationMode::Linear,
            ),
        };

        let (translation, rotation) = root_motion.compute_delta_raw_loop(0.0, 2.0, 1.0);

        assert!(translation.length() < 1e-5);
        assert!(rotation.dot(Quat::IDENTITY).abs() > 0.999);

        let (translation, rotation) = root_motion.compute_delta_raw_loop(1.0, 2.0, 1.0);

        assert!((translation.x - 1.0).abs() < 1e-5);
        assert!(translation.z.abs() < 1e-5);
        assert!(
            rotation
                .dot(Quat::from_rotation_y(std::f32::consts::PI))
                .abs()
                > 0.999
        );
    }

    #[test]
    fn test_root_motion_delta_once_uses_relative_transform_space() {
        let root_motion = RootMotionTrack {
            translations: AnimationCurve::new(
                vec![kf(0.0, Vec3::ZERO), kf(1.0, Vec3::new(1.0, 0.0, 0.0))],
                InterpolationMode::Linear,
            ),
            rotations: AnimationCurve::new(
                vec![
                    kf(0.0, Quat::IDENTITY),
                    kf(1.0, Quat::from_rotation_y(std::f32::consts::FRAC_PI_2)),
                ],
                InterpolationMode::Linear,
            ),
        };

        let (translation, rotation) = root_motion.compute_delta(0.5, 1.0, 1.0, LoopMode::Once);
        let expected_translation =
            Quat::from_rotation_y(-std::f32::consts::FRAC_PI_4) * Vec3::new(0.5, 0.0, 0.0);

        assert!((translation - expected_translation).length() < 1e-5);
        assert!(
            rotation
                .dot(Quat::from_rotation_y(std::f32::consts::FRAC_PI_4))
                .abs()
                > 0.999
        );
    }

    #[test]
    fn test_root_motion_delta_raw_loop_uses_start_relative_transform_space() {
        let start_rotation = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let root_motion = RootMotionTrack {
            translations: AnimationCurve::new(
                vec![kf(0.0, Vec3::ZERO), kf(1.0, Vec3::new(1.0, 0.0, 0.0))],
                InterpolationMode::Linear,
            ),
            rotations: AnimationCurve::new(
                vec![kf(0.0, start_rotation), kf(1.0, start_rotation)],
                InterpolationMode::Linear,
            ),
        };

        let (translation, rotation) = root_motion.compute_delta_raw_loop(0.0, 1.0, 1.0);
        let expected_translation = start_rotation.conjugate() * Vec3::new(1.0, 0.0, 0.0);

        assert!((translation - expected_translation).length() < 1e-5);
        assert!(rotation.dot(Quat::IDENTITY).abs() > 0.999);
    }

    #[test]
    fn new_empty_clip_bincode_round_trips_through_the_loader() {
        // The editor's "New Clip" writes exactly these bytes; they must load back
        // as a valid, empty clip with the requested timing.
        let clip = AnimationClip3D::new(AssetId::NIL, 2.0, 24.0);
        let bytes = bincode::serialize(&clip).expect("serialize clip");
        let mut ctx = LoadContext::new(AssetId::new());
        let loaded = AnimationClip3DLoader
            .load(&bytes, &mut ctx)
            .expect("load clip");
        assert_eq!(loaded.duration, 2.0);
        assert_eq!(loaded.sample_rate, 24.0);
        assert!(loaded.tracks.is_empty());
        assert_eq!(loaded.skeleton_id, AssetId::NIL);
    }
}

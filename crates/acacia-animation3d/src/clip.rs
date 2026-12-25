// Batch 2: AnimationClip3D, BoneTrack, LoopMode, AdditiveMode

use serde::{Deserialize, Serialize};

use crate::pose::PoseBuffer;
use crate::skeleton::{BoneTransform, Skeleton3D};
use crate::sync::SyncMarker;
use crate::tags::AnimationTag;
use acacia_curve::Curve;

use acacia_core::AssetId;
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use glam::{Quat, Vec3};

pub(crate) mod acl_curve;
mod compression;
pub mod streaming;
mod tracks;
pub use acl_curve::CurveCompressionError;
pub use compression::{
    ClipCompressionError, ClipCompressionSettings, MorphTrackKey, ResolvedClipCompression, RootMotionErrorBounds,
    TransformErrorBounds,
};
pub use streaming::{ClipStreamError, ClipTrackStorage};
pub use tracks::ClipTracks;

/// The schema identifier of an authored 3D clip document.
pub const ANIMATION_CLIP_SCHEMA: &str = "acacia.animation_clip_3d";

const CLIP_VERSION: u16 = 0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LoopMode {
    Once,
    Loop,
    PingPong,
}

impl LoopMode {
    /// Maps a raw time to a time inside a clip of `duration`.
    ///
    /// - **Once**: clamps to `[0, duration]`.
    /// - **Loop**: wraps with modulo (handles negative times).
    /// - **PingPong**: ping-pongs between `0` and `duration`.
    pub fn wrap(self, time: f32, duration: f32) -> f32 {
        if duration <= 0.0 {
            return 0.0;
        }

        match self {
            Self::Once => time.clamp(0.0, duration),
            Self::Loop => {
                let t = time % duration;
                // Rust's `%` preserves sign, so fix negative results.
                if t < 0.0 { t + duration } else { t }
            }
            Self::PingPong => {
                // Map time into [0, 2*duration) cycle, then reflect the second half.
                let cycle = 2.0 * duration;
                let mut t = time % cycle;
                if t < 0.0 {
                    t += cycle;
                }
                if t <= duration { t } else { cycle - t }
            }
        }
    }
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
    #[serde(with = "crate::clip::acl_curve::serde_curve")]
    pub translations: Curve<Vec3>,
    #[serde(with = "crate::clip::acl_curve::serde_curve")]
    pub rotations: Curve<Quat>,
    #[serde(with = "crate::clip::acl_curve::serde_curve")]
    pub scales: Curve<Vec3>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RootMotionTrack {
    #[serde(with = "crate::clip::acl_curve::serde_curve")]
    pub translations: Curve<Vec3>,
    #[serde(with = "crate::clip::acl_curve::serde_curve")]
    pub rotations: Curve<Quat>,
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
    pub fn compute_delta(&self, prev_time: f32, curr_time: f32, duration: f32, loop_mode: LoopMode) -> (Vec3, Quat) {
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
    pub fn compute_delta_raw_loop(&self, prev_raw_time: f32, curr_raw_time: f32, duration: f32) -> (Vec3, Quat) {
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
    let transform = RootMotionTransform { translation, rotation };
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
    magic: u32,
    version: u16,
    pub(crate) skeleton_id: AssetId,
    pub(crate) duration: f32,
    pub(crate) sample_rate: f32,
    pub(crate) tracks: ClipTrackStorage,
    pub(crate) tags: Vec<AnimationTag>,
    pub(crate) sync_markers: Vec<SyncMarker>,
    pub(crate) root_motion: Option<RootMotionTrack>,
    pub(crate) additive: AdditiveMode,
    pub(crate) loop_mode: LoopMode,
}

impl acacia_core::Resource for AnimationClip3D {}
impl acacia_core::Asset for AnimationClip3D {
    const TYPE_NAME: &'static str = "acacia.animation3d.animationclip3d";
}

pub struct AnimationClip3DLoader;

impl AssetLoader for AnimationClip3DLoader {
    type Asset = AnimationClip3D;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<AnimationClip3D, AssetError> {
        let clip: AnimationClip3D =
            crate::asset_codec::decode(bytes).map_err(|err| AssetError::Deserialize(err.to_string()))?;
        clip.validate_tracks()
            .map_err(|err| AssetError::Deserialize(err.to_string()))?;
        Ok(clip)
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

impl AnimationClip3D {
    /// Clip duration in seconds.
    pub fn duration(&self) -> f32 {
        self.duration
    }

    /// Animation sample rate in Hz.
    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    /// Total number of animation tracks.
    pub fn track_count(&self) -> usize {
        self.tracks.track_count()
    }

    pub(crate) fn root_motion_delta(&self, previous: f32, cursor: f32) -> crate::root_motion::RootMotionDelta {
        let Some(root) = &self.root_motion else {
            return crate::root_motion::RootMotionDelta::default();
        };
        let (translation, rotation) = if self.loop_mode == LoopMode::Loop && self.duration > 0.0 {
            root.compute_delta_raw_loop(previous, cursor, self.duration)
        } else {
            root.compute_delta(
                self.wrap_time(previous),
                self.wrap_time(cursor),
                self.duration,
                self.loop_mode,
            )
        };
        crate::root_motion::RootMotionDelta { translation, rotation }
    }

    /// Create a new empty animation clip.
    ///
    /// The clip starts with no tracks, no tags, `AdditiveMode::Normal`, and
    /// `LoopMode::Once`.
    pub(crate) fn new(skeleton_id: AssetId, duration: f32, sample_rate: f32) -> Self {
        Self {
            magic: 0x414e_434c,
            version: CLIP_VERSION,
            skeleton_id,
            duration,
            sample_rate,
            tracks: ClipTrackStorage::default(),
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
    pub(crate) fn wrap_time(&self, time: f32) -> f32 {
        self.loop_mode.wrap(time, self.duration)
    }

    /// Sample all bone tracks at the given `time` and write results into
    /// `output`.
    ///
    /// The time is first wrapped according to the clip's [`LoopMode`]. For each
    /// [`BoneTrack`], the translation, rotation, and scale curves are sampled
    /// and written to `output.transforms[bone_index]`. Bones without a
    /// corresponding track are left unchanged, allowing callers to pre-fill the
    /// buffer with a rest pose or a previous layer's output.
    pub(crate) fn sample(
        &self,
        time: f32,
        skeleton: &Skeleton3D,
        output: &mut PoseBuffer,
    ) -> Result<(), ClipStreamError> {
        let t = self.wrap_time(time);
        self.tracks.resident()?.sample(t, skeleton, output);
        Ok(())
    }

    pub(crate) fn validate_tracks(&self) -> Result<(), ClipStreamError> {
        if self.magic != 0x414e_434c || self.version != CLIP_VERSION {
            return Err(ClipStreamError::Invalid("unsupported animation clip header".into()));
        }
        if !self.duration.is_finite() || self.duration < 0.0 {
            return Err(ClipStreamError::Invalid("invalid clip duration".into()));
        }
        match &self.tracks {
            ClipTrackStorage::Resident(tracks) => tracks.validate(),
            ClipTrackStorage::Segmented(index) => index.validate(self.duration),
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/clip/mod.rs"]
mod tests;

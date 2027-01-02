//! Track blend modes, playback options, active/queued track entries, error types,
//! and deterministic state snapshots for [`super::TrackMixer2D`].

use std::fmt;

use acacia_animation_core::{ActiveTagTracker, AnimationFade, BoneMask, LoopMode};
use acacia_core::AssetId;
use acacia_core::playback::{PlaybackHandle, PlaybackOwner};
use acacia_curve::Ease;
use serde::{Deserialize, Serialize};

pub const MAX_TRACKS_2D: usize = 32;
pub const MAX_MIXING_FROM_PER_TRACK_2D: usize = 8;
pub const MAX_TRACK_QUEUE_2D: usize = 16;
pub const MAX_MIX_TABLE_ENTRIES_2D: usize = 1024;

/// How a track blends its keyed properties onto lower tracks or the setup pose.
#[repr(u8)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum TrackMixBlend {
    /// Blends over the current accumulated pose (or setup pose when `TrackMixer2D::apply`
    /// resets the pose at the start of the frame).
    #[default]
    Replace = 0,
    /// Always blends from the skeleton's authored setup pose.
    Setup = 1,
    /// Blends from the setup pose on the first track touching a property in this
    /// evaluation pass, and blends over the accumulated pose on subsequent touches.
    First = 2,
    /// Adds the clip's setup-relative delta onto the current accumulated pose.
    Add = 3,
}

impl TrackMixBlend {
    pub(crate) const fn from_raw(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Replace),
            1 => Some(Self::Setup),
            2 => Some(Self::First),
            3 => Some(Self::Add),
            _ => None,
        }
    }
}

/// Script-facing options for playing or chaining an [`super::AnimationClip2D`]
/// on a track of an [`crate::skeletal_animator::Animator2D`].
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct TrackPlayOptions {
    pub looped: bool,
    /// The blend from the clip the track shows, or `None` for the one the
    /// animator's mix table holds for the two clips. A fade of 0 seconds cuts.
    pub fade: Option<AnimationFade>,
    pub mix_blend: TrackMixBlend,
    pub alpha: f32,
    pub speed: f32,
    pub hold_previous: bool,
    pub shortest_rotation: bool,
    pub event_threshold: f32,
    pub attachment_threshold: f32,
    pub draw_order_threshold: f32,
    pub owner: PlaybackOwner,
}

impl TrackPlayOptions {
    /// Replaces [`Self::looped`].
    pub fn with_looped(mut self, looped: bool) -> Self {
        self.looped = looped;
        self
    }

    /// Replaces [`Self::fade`].
    pub fn with_fade(mut self, fade: AnimationFade) -> Self {
        self.fade = Some(fade);
        self
    }

    /// Replaces [`Self::mix_blend`].
    pub fn with_mix_blend(mut self, mix_blend: TrackMixBlend) -> Self {
        self.mix_blend = mix_blend;
        self
    }

    /// Replaces [`Self::alpha`].
    pub fn with_alpha(mut self, alpha: f32) -> Self {
        self.alpha = alpha;
        self
    }

    /// Replaces [`Self::speed`].
    pub fn with_speed(mut self, speed: f32) -> Self {
        self.speed = speed;
        self
    }

    /// Replaces [`Self::hold_previous`].
    pub fn with_hold_previous(mut self, hold_previous: bool) -> Self {
        self.hold_previous = hold_previous;
        self
    }

    /// Replaces [`Self::shortest_rotation`].
    pub fn with_shortest_rotation(mut self, shortest_rotation: bool) -> Self {
        self.shortest_rotation = shortest_rotation;
        self
    }

    /// Replaces [`Self::event_threshold`].
    pub fn with_event_threshold(mut self, event_threshold: f32) -> Self {
        self.event_threshold = event_threshold;
        self
    }

    /// Replaces [`Self::attachment_threshold`].
    pub fn with_attachment_threshold(mut self, attachment_threshold: f32) -> Self {
        self.attachment_threshold = attachment_threshold;
        self
    }

    /// Replaces [`Self::draw_order_threshold`].
    pub fn with_draw_order_threshold(mut self, draw_order_threshold: f32) -> Self {
        self.draw_order_threshold = draw_order_threshold;
        self
    }

    /// Replaces [`Self::owner`].
    pub fn with_owner(mut self, owner: PlaybackOwner) -> Self {
        self.owner = owner;
        self
    }
}

impl Default for TrackPlayOptions {
    fn default() -> Self {
        Self {
            looped: false,
            fade: None,
            mix_blend: TrackMixBlend::Replace,
            alpha: 1.0,
            speed: 1.0,
            hold_previous: false,
            shortest_rotation: true,
            event_threshold: 0.0,
            attachment_threshold: 0.0,
            draw_order_threshold: 0.0,
            owner: PlaybackOwner::NONE,
        }
    }
}

impl TrackPlayOptions {
    #[cfg(any(test, feature = "render"))]
    pub(crate) fn to_internal(self) -> TrackPlayOptions2D {
        TrackPlayOptions2D {
            loop_mode: if self.looped { LoopMode::Loop } else { LoopMode::Once },
            fade: self.fade,
            mix_blend: self.mix_blend,
            alpha: self.alpha,
            time_scale: self.speed,
            reverse: false,
            shortest_rotation: self.shortest_rotation,
            hold_previous: self.hold_previous,
            event_threshold: self.event_threshold,
            mix_attachment_threshold: self.attachment_threshold,
            mix_draw_order_threshold: self.draw_order_threshold,
            bone_mask: None,
            owner: self.owner,
            playback: PlaybackHandle::INVALID,
        }
    }
}

/// Configuration for playing or queueing a clip or empty fade-out on a [`super::TrackMixer2D`].
#[derive(Debug, Clone, PartialEq)]
pub struct TrackPlayOptions2D {
    pub loop_mode: LoopMode,
    /// Explicit crossfade override; `None` looks up `(from_clip, to_clip)` in the mixer's
    /// transition table and falls back to `TrackMixer2D::default_fade`.
    pub fade: Option<AnimationFade>,
    pub mix_blend: TrackMixBlend,
    pub alpha: f32,
    pub time_scale: f32,
    pub reverse: bool,
    pub shortest_rotation: bool,
    pub hold_previous: bool,
    pub event_threshold: f32,
    pub mix_attachment_threshold: f32,
    pub mix_draw_order_threshold: f32,
    pub bone_mask: Option<BoneMask>,
    pub owner: PlaybackOwner,
    pub playback: PlaybackHandle,
}

impl Default for TrackPlayOptions2D {
    fn default() -> Self {
        Self {
            loop_mode: LoopMode::Once,
            fade: None,
            mix_blend: TrackMixBlend::Replace,
            alpha: 1.0,
            time_scale: 1.0,
            reverse: false,
            shortest_rotation: true,
            hold_previous: false,
            event_threshold: 0.0,
            mix_attachment_threshold: 0.0,
            mix_draw_order_threshold: 0.0,
            bone_mask: None,
            owner: PlaybackOwner::default(),
            playback: PlaybackHandle::INVALID,
        }
    }
}

impl TrackPlayOptions2D {
    pub fn with_loop_mode(mut self, loop_mode: LoopMode) -> Self {
        self.loop_mode = loop_mode;
        self
    }

    pub fn with_fade(mut self, fade: AnimationFade) -> Self {
        self.fade = Some(fade);
        self
    }

    pub fn with_mix_blend(mut self, mix_blend: TrackMixBlend) -> Self {
        self.mix_blend = mix_blend;
        self
    }

    pub fn with_alpha(mut self, alpha: f32) -> Self {
        self.alpha = alpha;
        self
    }

    pub fn with_time_scale(mut self, time_scale: f32) -> Self {
        self.time_scale = time_scale;
        self
    }

    pub fn with_reverse(mut self, reverse: bool) -> Self {
        self.reverse = reverse;
        self
    }

    pub fn with_shortest_rotation(mut self, shortest_rotation: bool) -> Self {
        self.shortest_rotation = shortest_rotation;
        self
    }

    pub fn with_hold_previous(mut self, hold_previous: bool) -> Self {
        self.hold_previous = hold_previous;
        self
    }

    pub fn with_event_threshold(mut self, threshold: f32) -> Self {
        self.event_threshold = threshold;
        self
    }

    pub fn with_mix_attachment_threshold(mut self, threshold: f32) -> Self {
        self.mix_attachment_threshold = threshold;
        self
    }

    pub fn with_mix_draw_order_threshold(mut self, threshold: f32) -> Self {
        self.mix_draw_order_threshold = threshold;
        self
    }

    pub fn with_bone_mask(mut self, bone_mask: BoneMask) -> Self {
        self.bone_mask = Some(bone_mask);
        self
    }

    pub fn with_owner(mut self, owner: PlaybackOwner) -> Self {
        self.owner = owner;
        self
    }

    pub fn with_playback(mut self, playback: PlaybackHandle) -> Self {
        self.playback = playback;
        self
    }

    pub fn validate(&self) -> Result<(), TrackMixerError2D> {
        if !self.alpha.is_finite() || !(0.0..=1.0).contains(&self.alpha) {
            return Err(TrackMixerError2D::InvalidParameter("alpha must be finite in 0..=1"));
        }
        if !self.time_scale.is_finite() || self.time_scale < 0.0 {
            return Err(TrackMixerError2D::InvalidParameter(
                "time_scale must be finite and >= 0 (use reverse for backwards playback)",
            ));
        }
        for (name, threshold) in [
            ("event_threshold", self.event_threshold),
            ("mix_attachment_threshold", self.mix_attachment_threshold),
            ("mix_draw_order_threshold", self.mix_draw_order_threshold),
        ] {
            if !threshold.is_finite() || !(0.0..=1.0).contains(&threshold) {
                return Err(TrackMixerError2D::InvalidParameter(name));
            }
        }
        if let Some(fade) = self.fade {
            validate_animation_fade(fade)?;
        }
        if let Some(mask) = &self.bone_mask
            && mask
                .weights()
                .iter()
                .any(|w| !w.is_finite() || !(0.0..=1.0).contains(w))
        {
            return Err(TrackMixerError2D::InvalidParameter(
                "bone_mask weights must be finite in 0..=1",
            ));
        }
        Ok(())
    }
}

pub(crate) fn validate_animation_fade(fade: AnimationFade) -> Result<(), TrackMixerError2D> {
    if !fade.seconds.is_finite() || fade.seconds < 0.0 {
        return Err(TrackMixerError2D::InvalidParameter(
            "fade seconds must be finite and >= 0",
        ));
    }
    Ok(())
}

/// Error returned by [`super::TrackMixer2D`] operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrackMixerError2D {
    TrackOutOfBounds { track: usize, max: usize },
    QueueFull { track: usize, max: usize },
    MixTableFull(usize),
    NilClipId,
    InvalidParameter(&'static str),
}

impl fmt::Display for TrackMixerError2D {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TrackOutOfBounds { track, max } => {
                write!(f, "track index {track} exceeds maximum track count {max}")
            }
            Self::QueueFull { track, max } => {
                write!(f, "track {track} follow-on queue is full ({max} entries)")
            }
            Self::MixTableFull(max) => write!(f, "mix transition table is full ({max} entries)"),
            Self::NilClipId => write!(f, "clip AssetId must not be nil"),
            Self::InvalidParameter(msg) => write!(f, "invalid track parameter: {msg}"),
        }
    }
}

impl std::error::Error for TrackMixerError2D {}

/// Runtime state of an active or outgoing (`mixing_from`) entry on a track.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackEntry2D {
    /// `Some(id)` for an authored [`super::AnimationClip2D`]; `None` for an `<empty>` fade-out entry.
    pub(crate) clip_id: Option<AssetId>,
    pub(crate) loop_mode: LoopMode,
    pub(crate) mix_blend: TrackMixBlend,
    pub(crate) alpha: f32,
    pub(crate) time_scale: f32,
    pub(crate) reverse: bool,
    pub(crate) shortest_rotation: bool,
    pub(crate) hold_previous: bool,
    pub(crate) event_threshold: f32,
    pub(crate) mix_attachment_threshold: f32,
    pub(crate) mix_draw_order_threshold: f32,
    pub(crate) bone_mask: Option<BoneMask>,
    pub(crate) owner: PlaybackOwner,
    #[serde(default)]
    pub(crate) playback: PlaybackHandle,
    pub(crate) previous_cursor: f32,
    pub(crate) cursor: f32,
    pub(crate) cursor_initialized: bool,
    pub(crate) track_elapsed: f32,
    pub(crate) mix_time: f32,
    pub(crate) mix_duration: f32,
    pub(crate) mix_curve: Ease,
    #[serde(default)]
    pub(crate) completed: bool,
    pub(crate) just_completed: bool,
    pub(crate) mixing_from: Vec<TrackEntry2D>,
}

impl TrackEntry2D {
    pub(crate) fn new(clip_id: Option<AssetId>, options: TrackPlayOptions2D, fade: AnimationFade) -> Self {
        let initial_cursor_ready = !options.reverse || clip_id.is_none();
        Self {
            clip_id,
            loop_mode: options.loop_mode,
            mix_blend: options.mix_blend,
            alpha: options.alpha,
            time_scale: options.time_scale,
            reverse: options.reverse,
            shortest_rotation: options.shortest_rotation,
            hold_previous: options.hold_previous,
            event_threshold: options.event_threshold,
            mix_attachment_threshold: options.mix_attachment_threshold,
            mix_draw_order_threshold: options.mix_draw_order_threshold,
            bone_mask: options.bone_mask,
            owner: options.owner,
            playback: options.playback,
            previous_cursor: 0.0,
            cursor: 0.0,
            cursor_initialized: initial_cursor_ready,
            track_elapsed: 0.0,
            mix_time: 0.0,
            mix_duration: fade.seconds,
            mix_curve: fade.curve,
            completed: false,
            just_completed: false,
            mixing_from: Vec::new(),
        }
    }

    pub fn clip_id(&self) -> Option<AssetId> {
        self.clip_id
    }

    pub fn is_empty_animation(&self) -> bool {
        self.clip_id.is_none()
    }

    pub fn loop_mode(&self) -> LoopMode {
        self.loop_mode
    }

    pub fn mix_blend(&self) -> TrackMixBlend {
        self.mix_blend
    }

    pub fn alpha(&self) -> f32 {
        self.alpha
    }

    pub fn set_alpha(&mut self, alpha: f32) -> Result<(), TrackMixerError2D> {
        if !alpha.is_finite() || !(0.0..=1.0).contains(&alpha) {
            return Err(TrackMixerError2D::InvalidParameter("alpha must be finite in 0..=1"));
        }
        self.alpha = alpha;
        Ok(())
    }

    pub fn time_scale(&self) -> f32 {
        self.time_scale
    }

    pub fn set_time_scale(&mut self, time_scale: f32) -> Result<(), TrackMixerError2D> {
        if !time_scale.is_finite() || time_scale < 0.0 {
            return Err(TrackMixerError2D::InvalidParameter(
                "time_scale must be finite and >= 0",
            ));
        }
        self.time_scale = time_scale;
        Ok(())
    }

    pub fn reverse(&self) -> bool {
        self.reverse
    }

    pub fn shortest_rotation(&self) -> bool {
        self.shortest_rotation
    }

    pub fn hold_previous(&self) -> bool {
        self.hold_previous
    }

    pub fn event_threshold(&self) -> f32 {
        self.event_threshold
    }

    pub fn mix_attachment_threshold(&self) -> f32 {
        self.mix_attachment_threshold
    }

    pub fn mix_draw_order_threshold(&self) -> f32 {
        self.mix_draw_order_threshold
    }

    pub fn bone_mask(&self) -> Option<&BoneMask> {
        self.bone_mask.as_ref()
    }

    pub fn owner(&self) -> PlaybackOwner {
        self.owner
    }

    pub fn playback(&self) -> PlaybackHandle {
        self.playback
    }

    pub fn track_elapsed(&self) -> f32 {
        self.track_elapsed
    }

    pub fn raw_cursor(&self) -> f32 {
        self.cursor
    }

    pub fn previous_raw_cursor(&self) -> f32 {
        self.previous_cursor
    }

    pub fn seek_raw_cursor(&mut self, cursor: f32) -> Result<(), TrackMixerError2D> {
        if !cursor.is_finite() {
            return Err(TrackMixerError2D::InvalidParameter("seek cursor must be finite"));
        }
        self.previous_cursor = cursor;
        self.cursor = cursor;
        self.cursor_initialized = true;
        Ok(())
    }

    pub fn mix_time(&self) -> f32 {
        self.mix_time
    }

    pub fn mix_duration(&self) -> f32 {
        self.mix_duration
    }

    pub fn mix_curve(&self) -> Ease {
        self.mix_curve
    }

    /// Eased incoming crossfade factor in `0.0..=1.0` (`1.0` when not crossfading).
    pub fn mix_factor(&self) -> f32 {
        if self.mixing_from.is_empty() || self.mix_duration <= 0.0 {
            1.0
        } else {
            self.mix_curve
                .evaluate((self.mix_time / self.mix_duration).clamp(0.0, 1.0))
        }
    }

    pub fn just_completed(&self) -> bool {
        self.just_completed
    }

    pub fn is_complete(&self, clip_duration: f32) -> bool {
        match self.clip_id {
            None => self.mixing_from.is_empty() || self.mix_time >= self.mix_duration,
            Some(_) => self.loop_mode == LoopMode::Once && self.track_elapsed >= clip_duration.max(0.0),
        }
    }

    pub fn sampled_time(&self, duration: f32) -> f32 {
        if duration <= 0.0 {
            return 0.0;
        }
        let raw = if !self.cursor_initialized && self.reverse {
            duration
        } else {
            self.cursor
        };
        if self.reverse && self.loop_mode == LoopMode::Loop && raw == duration {
            return duration;
        }
        self.loop_mode.wrap(raw, duration)
    }

    pub fn mixing_from(&self) -> &[TrackEntry2D] {
        &self.mixing_from
    }

    pub(crate) fn ensure_cursor_initialized(&mut self, duration: f32) {
        if !self.cursor_initialized {
            let start = if self.reverse { duration.max(0.0) } else { 0.0 };
            self.previous_cursor = start;
            self.cursor = start;
            self.cursor_initialized = true;
        }
    }
}

/// Follow-on entry queued on a track via [`super::TrackMixer2D::queue_animation`] or
/// [`super::TrackMixer2D::queue_empty_animation`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueuedTrackEntry2D {
    pub clip_id: Option<AssetId>,
    /// Explicit delay in seconds on the predecessor entry's `track_elapsed`, or `None`
    /// to start at `(predecessor_duration - fade_seconds).max(0.0)`.
    pub delay: Option<f32>,
    pub loop_mode: LoopMode,
    pub fade_seconds: Option<f32>,
    pub fade_curve: Ease,
    pub mix_blend: TrackMixBlend,
    pub alpha: f32,
    pub time_scale: f32,
    pub reverse: bool,
    pub shortest_rotation: bool,
    pub hold_previous: bool,
    pub event_threshold: f32,
    pub mix_attachment_threshold: f32,
    pub mix_draw_order_threshold: f32,
    pub bone_mask: Option<BoneMask>,
    pub owner: PlaybackOwner,
    #[serde(default)]
    pub playback: PlaybackHandle,
}

impl QueuedTrackEntry2D {
    pub(crate) fn from_options(clip_id: Option<AssetId>, delay: Option<f32>, options: TrackPlayOptions2D) -> Self {
        Self {
            clip_id,
            delay,
            loop_mode: options.loop_mode,
            fade_seconds: options.fade.map(|f| f.seconds),
            fade_curve: options.fade.map_or(Ease::Linear, |f| f.curve),
            mix_blend: options.mix_blend,
            alpha: options.alpha,
            time_scale: options.time_scale,
            reverse: options.reverse,
            shortest_rotation: options.shortest_rotation,
            hold_previous: options.hold_previous,
            event_threshold: options.event_threshold,
            mix_attachment_threshold: options.mix_attachment_threshold,
            mix_draw_order_threshold: options.mix_draw_order_threshold,
            bone_mask: options.bone_mask,
            owner: options.owner,
            playback: options.playback,
        }
    }

    pub(crate) fn into_options(self) -> TrackPlayOptions2D {
        TrackPlayOptions2D {
            loop_mode: self.loop_mode,
            fade: self
                .fade_seconds
                .map(|seconds| AnimationFade::new(seconds, self.fade_curve)),
            mix_blend: self.mix_blend,
            alpha: self.alpha,
            time_scale: self.time_scale,
            reverse: self.reverse,
            shortest_rotation: self.shortest_rotation,
            hold_previous: self.hold_previous,
            event_threshold: self.event_threshold,
            mix_attachment_threshold: self.mix_attachment_threshold,
            mix_draw_order_threshold: self.mix_draw_order_threshold,
            bone_mask: self.bone_mask,
            owner: self.owner,
            playback: self.playback,
        }
    }
}

/// Deterministic serializable state of one track slot for checkpoint capture/restore.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TrackSlotSnapshot2D {
    pub current: Option<TrackEntry2D>,
    pub queue: Vec<QueuedTrackEntry2D>,
    pub tag_tracker: ActiveTagTracker,
}

/// Serializable representation of an [`AnimationFade`] inside [`TrackMixerSnapshot2D`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FadeSnapshot2D {
    pub seconds: f32,
    pub curve: Ease,
}

impl Default for FadeSnapshot2D {
    fn default() -> Self {
        Self::from(AnimationFade::default())
    }
}

impl From<AnimationFade> for FadeSnapshot2D {
    fn from(fade: AnimationFade) -> Self {
        Self {
            seconds: fade.seconds,
            curve: fade.curve,
        }
    }
}

impl From<FadeSnapshot2D> for AnimationFade {
    fn from(snap: FadeSnapshot2D) -> Self {
        Self::new(snap.seconds, snap.curve)
    }
}

/// Deterministic serializable state of an entire [`super::TrackMixer2D`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackMixerSnapshot2D {
    pub speed: f32,
    #[serde(default)]
    pub default_fade: FadeSnapshot2D,
    #[serde(default)]
    pub mix_table: Vec<((uuid::Uuid, uuid::Uuid), FadeSnapshot2D)>,
    pub tracks: Vec<TrackSlotSnapshot2D>,
}

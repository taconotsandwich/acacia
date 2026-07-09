//! In-world video surface components (feature `world`).
//!
//! A [`VideoPlayer`] attached to an entity presents a decoded video clip through
//! an explicit render mode: material override, API-only runtime texture, or
//! camera-near-plane fullscreen cutscene. Transport mirrors the UI `<Video>`
//! element (play / pause / stop / loop / speed / seek), so the same clip plays
//! identically on a UI panel or a 3D screen.

use acacia_core::AssetRef;
use acacia_ecs::Component;
use acacia_loader::Handle;
use serde::{Deserialize, Serialize};

use crate::clip::VideoClip;
use crate::instance::{PlaybackState, VideoPlayback};

/// How a [`VideoPlayer`]'s decoded frame is presented.
///
/// The decode/transport/audio core is surface-agnostic; this selects which
/// surface consumes the per-entity runtime texture each frame. The texture
/// itself is always produced and is queryable via
/// [`crate::world::WorldVideoTextures::texture_for`], so an [`Self::ApiOnly`]
/// player can be routed anywhere by a script.
// `repr(u8)` pins the discriminants (0/1/2) since they cross the C# FFI boundary
// as a `u8` (see `api/video.toml` and the C# `VideoRenderMode` enum).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(u8)]
pub enum VideoRenderMode {
    /// Bind the frame to the entity's `MeshRenderer` material base color
    /// (the default; requires a `MeshRenderer`).
    #[default]
    MaterialOverride = 0,
    /// Decode and produce the runtime texture only; do not bind it automatically
    /// (any prior material binding is cleared). The texture handle is exposed for
    /// any consumer (a custom material slot, a UI surface, a script). No
    /// `MeshRenderer` is required.
    ApiOnly = 1,
    /// Present the frame fullscreen over the 3D rendered world (a cutscene). The world
    /// system routes the resolved texture to the `VideoCutscene` render pass;
    /// at most one cutscene plays at a time (last writer wins).
    CameraNearPlane = 2,
}

/// ECS component: plays a [`VideoClip`] onto the owning entity's mesh material.
///
/// The authoring fields (`looping`, `speed`, `render_mode`, `desired_state`,
/// `pending_seek`, `pending_seek_frame`, `clip`) are what scripts set; `live`,
/// duration, dimensions, and frame metadata are maintained by the world system.
/// The GPU runtime texture itself is owned by the world system's per-entity
/// registry (so it is freed when the entity despawns), not stored here.
//
// The authored fields (`looping`, `speed`, `render_mode`, `desired_state`,
// `clip`) round-trip through `serde` so a `VideoPlayer` can be saved in a node
// file and edited in the inspector via the node descriptor (see
// [`crate::node_descriptors`]). The runtime fields (`live`, the readbacks, the
// one-shot seeks) are `#[serde(skip)]` and rebuilt by the world system.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoPlayer {
    /// Whether playback loops at the end of the clip.
    #[serde(default)]
    pub looping: bool,
    /// Playback speed multiplier (1.0 = real time).
    #[serde(default = "default_speed")]
    pub speed: f32,
    /// How the decoded frame is presented (see [`VideoRenderMode`]).
    #[serde(default)]
    pub render_mode: VideoRenderMode,
    /// Transport state requested by script. The world system applies it to the
    /// live playback each tick (and audio + frame selection follow the live
    /// state). Defaults to [`PlaybackState::Stopped`].
    #[serde(default)]
    pub desired_state: PlaybackState,
    /// The assigned clip, as a serializable asset reference ([`AssetRef::nil`]
    /// means "no clip"). This is the authored source of truth; the world system
    /// resolves it into [`Self::clip_handle`] and (re)creates [`Self::live`]
    /// when the referenced id changes.
    #[serde(default)]
    pub clip: AssetRef<VideoClip>,

    /// Resolved live handle for [`Self::clip`] (runtime-only, not serialized).
    /// Set directly by [`Self::set_clip`] so a script-provided handle plays
    /// immediately without a round-trip through the asset server; otherwise the
    /// world system resolves it from [`Self::clip`] via the server (e.g. for a
    /// deserialized player). Kept in sync with [`Self::clip`]'s id.
    #[serde(skip)]
    pub clip_handle: Option<Handle<VideoClip>>,

    /// One-shot seek target in seconds; consumed (and cleared) by the world
    /// system on the next tick. Runtime-only (not serialized).
    #[serde(skip)]
    pub pending_seek: Option<f64>,
    /// One-shot seek target by decoded frame index; consumed by the world system
    /// on the next tick. If both time and frame seeks are queued, the frame seek
    /// wins because it is the more exact request. Runtime-only (not serialized).
    #[serde(skip)]
    pub pending_seek_frame: Option<u32>,
    /// Live playback state, (re)created by the world system when [`Self::clip`]
    /// changes. `None` until a clip is assigned and the system has run.
    /// Runtime-only (not serialized).
    #[serde(skip)]
    pub live: Option<VideoPlayback>,
    /// Read-back: duration (seconds) of the assigned clip; 0 until known.
    #[serde(skip)]
    pub duration: f64,
    /// Read-back: number of frames in the assigned clip; 0 until known.
    #[serde(skip)]
    pub frame_count: u32,
    /// Read-back: nominal frame rate of the assigned clip; 0 until known.
    #[serde(skip)]
    pub frame_rate: f32,
    /// Read-back: width in pixels of the assigned clip; 0 until known.
    #[serde(skip)]
    pub width: u32,
    /// Read-back: height in pixels of the assigned clip; 0 until known.
    #[serde(skip)]
    pub height: u32,
}

/// Default playback speed (real time). Used by `#[serde(default)]` so a clip
/// authored without an explicit speed plays at 1.0 rather than 0.0.
fn default_speed() -> f32 {
    1.0
}

impl Default for VideoPlayer {
    fn default() -> Self {
        Self {
            looping: false,
            speed: 1.0,
            render_mode: VideoRenderMode::MaterialOverride,
            desired_state: PlaybackState::Stopped,
            pending_seek: None,
            pending_seek_frame: None,
            clip: AssetRef::nil(),
            clip_handle: None,
            live: None,
            duration: 0.0,
            frame_count: 0,
            frame_rate: 0.0,
            width: 0,
            height: 0,
        }
    }
}

impl Component for VideoPlayer {
    fn name() -> &'static str {
        "VideoPlayer"
    }
}

impl VideoPlayer {
    /// A stopped player with no clip assigned.
    pub fn new() -> Self {
        Self::default()
    }

    /// A player that will autoplay `clip` once the world system runs. Records
    /// both the serializable [`AssetRef`] and the live handle (so it plays
    /// without a round-trip through the asset server).
    pub fn playing(clip: Handle<VideoClip>) -> Self {
        Self {
            clip: AssetRef::new(clip.id()),
            clip_handle: Some(clip),
            desired_state: PlaybackState::Playing,
            ..Self::default()
        }
    }

    /// A player referencing `clip` by serializable [`AssetRef`] (the form used
    /// when constructing from authored/deserialized data). Stopped by default;
    /// the world system resolves the ref to a handle via the asset server.
    pub fn from_ref(clip: AssetRef<VideoClip>) -> Self {
        Self {
            clip,
            ..Self::default()
        }
    }

    /// Assign (or replace) the clip from a live handle. Records the handle's
    /// asset id as the serializable [`AssetRef`] and caches the handle so the
    /// world system can build the live playback immediately (no server lookup).
    pub fn set_clip(&mut self, clip: Handle<VideoClip>) {
        self.clip = AssetRef::new(clip.id());
        self.clip_handle = Some(clip);
    }

    /// Assign (or replace) the clip from a serializable [`AssetRef`]. Drops the
    /// cached handle when the id changes so the world system re-resolves it.
    pub fn set_clip_ref(&mut self, clip: AssetRef<VideoClip>) {
        if self.clip.id() != clip.id() {
            self.clip_handle = None;
        }
        self.clip = clip;
    }

    /// Clear the assigned clip. The world system tears down the live playback on
    /// the next tick.
    pub fn clear_clip(&mut self) {
        self.clip = AssetRef::nil();
        self.clip_handle = None;
    }

    /// Whether a (non-nil) clip is assigned.
    pub fn has_clip(&self) -> bool {
        !self.clip.is_nil()
    }

    /// Request playback to start (or resume).
    pub fn play(&mut self) {
        self.desired_state = PlaybackState::Playing;
    }

    /// Request playback to pause, holding the current frame.
    pub fn pause(&mut self) {
        self.desired_state = PlaybackState::Paused;
    }

    /// Request playback to stop and rewind to the first frame.
    pub fn stop(&mut self) {
        self.desired_state = PlaybackState::Stopped;
    }

    /// Request a seek to `secs` (applied on the next tick).
    pub fn seek(&mut self, secs: f64) {
        self.pending_seek = Some(secs);
    }

    /// Request a seek to a decoded frame index (applied on the next tick).
    pub fn seek_frame(&mut self, frame: u32) {
        self.pending_seek_frame = Some(frame);
    }

    /// Current transport state (the live state if a clip is playing, else the
    /// requested state).
    pub fn state(&self) -> PlaybackState {
        self.live.as_ref().map_or(self.desired_state, |p| p.state)
    }

    /// Current playback position in seconds (0 with no live playback).
    pub fn position(&self) -> f64 {
        self.live.as_ref().map_or(0.0, |p| p.clock)
    }

    /// Whether a clip is currently playing.
    pub fn is_playing(&self) -> bool {
        self.state() == PlaybackState::Playing
    }

    /// Playback position as a fraction in `0.0..=1.0`.
    pub fn progress(&self) -> f64 {
        if self.duration > 0.0 {
            (self.position() / self.duration).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;
    use acacia_loader::Handle;

    #[test]
    fn default_is_stopped_without_clip() {
        let vp = VideoPlayer::new();
        assert_eq!(vp.state(), PlaybackState::Stopped);
        assert_eq!(vp.speed, 1.0);
        assert!(!vp.looping);
        assert!(vp.clip.is_nil());
        assert!(!vp.has_clip());
        assert!(vp.live.is_none());
        assert_eq!(vp.position(), 0.0);
        assert_eq!(vp.progress(), 0.0);
        assert!(!vp.is_playing());
    }

    #[test]
    fn transport_sets_desired_state_and_seek() {
        let mut vp = VideoPlayer::new();
        vp.play();
        assert_eq!(vp.desired_state, PlaybackState::Playing);
        assert!(vp.is_playing());
        vp.pause();
        assert_eq!(vp.desired_state, PlaybackState::Paused);
        vp.stop();
        assert_eq!(vp.desired_state, PlaybackState::Stopped);
        vp.seek(1.25);
        assert_eq!(vp.pending_seek, Some(1.25));
    }

    #[test]
    fn playing_constructor_sets_clip_and_state() {
        let handle = Handle::<VideoClip>::new(AssetId::new());
        let id = handle.id();
        let vp = VideoPlayer::playing(handle);
        assert!(vp.has_clip());
        assert_eq!(vp.clip.id(), id);
        assert_eq!(vp.desired_state, PlaybackState::Playing);
    }

    #[test]
    fn progress_uses_duration() {
        let mut vp = VideoPlayer::new();
        vp.duration = 2.0;
        // No live playback yet -> position 0.
        assert_eq!(vp.progress(), 0.0);
    }

    #[test]
    fn serde_round_trips_authored_fields_and_resets_runtime() {
        // A player carrying authored state AND runtime caches/read-backs.
        let id = AssetId::new();
        let mut vp = VideoPlayer::from_ref(AssetRef::new(id));
        vp.looping = true;
        vp.speed = 2.5;
        vp.render_mode = VideoRenderMode::CameraNearPlane;
        vp.desired_state = PlaybackState::Playing;
        // Runtime-only fields that must NOT serialize (they are rebuilt by the
        // world system on the next tick).
        vp.clip_handle = Some(Handle::<VideoClip>::new(id));
        vp.duration = 9.0;
        vp.frame_count = 270;
        vp.pending_seek = Some(3.0);

        let toml = toml::to_string(&vp).expect("VideoPlayer serializes");
        let back: VideoPlayer = toml::from_str(&toml).expect("VideoPlayer deserializes");

        // Authored fields survive.
        assert_eq!(back.clip.id(), id);
        assert!(back.has_clip());
        assert!(back.looping);
        assert_eq!(back.speed, 2.5);
        assert_eq!(back.render_mode, VideoRenderMode::CameraNearPlane);
        assert_eq!(back.desired_state, PlaybackState::Playing);
        // Runtime fields reset to defaults (the world system resolves clip_handle
        // from `clip` via the asset server on the next tick).
        assert!(back.clip_handle.is_none());
        assert_eq!(back.duration, 0.0);
        assert_eq!(back.frame_count, 0);
        assert!(back.pending_seek.is_none());
        assert!(back.live.is_none());
    }

    #[test]
    fn serde_defaults_fill_missing_fields() {
        // An empty table must yield a valid stopped player at real-time speed
        // (so a hand-authored or partially-migrated node never deserializes to a
        // 0.0-speed / wrong-state player).
        let vp: VideoPlayer = toml::from_str("").expect("empty table deserializes");
        assert!(vp.clip.is_nil());
        assert_eq!(vp.speed, 1.0);
        assert!(!vp.looping);
        assert_eq!(vp.render_mode, VideoRenderMode::MaterialOverride);
        assert_eq!(vp.desired_state, PlaybackState::Stopped);
    }

    #[test]
    fn default_render_mode_is_material_override() {
        assert_eq!(
            VideoPlayer::new().render_mode,
            VideoRenderMode::MaterialOverride
        );
        assert_eq!(
            VideoRenderMode::default(),
            VideoRenderMode::MaterialOverride
        );
        // The `playing` constructor keeps the default render mode.
        let handle = Handle::<VideoClip>::new(AssetId::new());
        assert_eq!(
            VideoPlayer::playing(handle).render_mode,
            VideoRenderMode::MaterialOverride
        );
    }
}

//! The 2D animation domain: the authored sprite-animation clip, its loader,
//! the `Animator2D` playback component, and the plugin that registers them.
//!
//! Shipped here:
//! - Asset types: [`SpriteAnimationClip`] and its stored form [`StoredSpriteAnimationClip`]
//! - Playback helpers: [`playback_frame_at`], [`playback_cycle_duration`],
//!   [`playback_repeat_duration`]
//! - Component: [`Animator2D`] + [`animator_2d_tick_system`]
//! - [`SpriteAnimationClipLoader`] for baked `.acaciadata` records
//! - [`AnimationPlugin2D`] — data-only registration (no GPU dependency)
//!
//! Clip frames are `Handle<acacia_render2d::sprite_asset::Sprite>` values, so
//! this crate sits *above* `acacia-render2d` rather than beside it. The 2D
//! collect step reaches the animator's resolved frame through the
//! `acacia_render2d::effective_sprite` registry, which keeps the dependency
//! one-directional.

#![forbid(unsafe_code)]

#[cfg(feature = "render")]
pub mod animator;
pub mod clip;
pub mod engine;
#[cfg(feature = "render")]
pub mod inspection;
#[cfg(feature = "render")]
pub mod loader;
#[cfg(feature = "render")]
pub mod node_descriptors;
#[cfg(feature = "render")]
pub mod plugin;
pub mod skeleton;

#[cfg(feature = "render")]
pub use animator::{
    Animator2D, Animator2DFinishedEvent, SpritePlayError, SpritePlayOptions, SpriteReplacement, animator_2d_tick_system,
};
pub use clip::{
    ClipPlaybackCursor, ClipTiming, FrameOffsetsError, PlaybackDirection, PlaybackStep, SpriteAnimationClip,
    StoredSpriteAnimationClip, build_frame_offsets, playback_cycle_duration, playback_frame_at,
    playback_repeat_duration,
};
#[cfg(feature = "render")]
pub use loader::SpriteAnimationClipLoader;
#[cfg(feature = "render")]
pub use node_descriptors::register_animator_2d_descriptor;
#[cfg(feature = "render")]
pub use plugin::{
    ANIMATOR2D_OVERRIDE_ID, AnimationPlugin2D, animator_2d_effective_sprite, register_animator_2d_effective_sprite,
};

pub mod script;

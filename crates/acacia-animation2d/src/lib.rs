//! The 2D animation domain: the authored sprite-animation clip, its loader,
//! the `Animator2D` playback component, and the plugin that registers them.
//!
//! Shipped here:
//! - Asset types: [`AnimationClip2D`] and its stored form [`StoredAnimationClip2D`]
//! - Playback helpers: [`playback_frame_at`], [`playback_cycle_duration`],
//!   [`playback_repeat_duration`]
//! - Component: [`Animator2D`] + [`animator2d_tick_system`]
//! - [`AnimationClip2DLoader`] for `.sprite-anim` cache records
//! - [`Animation2DPlugin`] — data-only registration (no GPU dependency)
//!
//! Clip frames are `Handle<acacia_render2d::sprite_asset::Sprite>` values, so
//! this crate sits *above* `acacia-render2d` rather than beside it. The 2D
//! collect step reaches the animator's resolved frame through the
//! `acacia_render2d::effective_sprite` registry, which keeps the dependency
//! one-directional.

#[cfg(feature = "render")]
pub mod animator;
pub mod clip;
#[cfg(feature = "render")]
pub mod loader;
#[cfg(feature = "render")]
pub mod node_descriptors;
#[cfg(feature = "render")]
pub mod plugin;

#[cfg(feature = "render")]
pub use animator::{animator2d_tick_system, Animator2D};
pub use clip::{
    playback_cycle_duration, playback_frame_at, playback_repeat_duration, AnimationClip2D,
    PlaybackDirection, StoredAnimationClip2D,
};
#[cfg(feature = "render")]
pub use loader::AnimationClip2DLoader;
#[cfg(feature = "render")]
pub use node_descriptors::register_animator2d_descriptor;
#[cfg(feature = "render")]
pub use plugin::{
    animator2d_effective_sprite, register_animator2d_effective_sprite, Animation2DPlugin,
    ANIMATOR2D_OVERRIDE_ID,
};

//! FFI exports for the `SpriteAnimator` 2D component.
//!
//! Scripts drive frame-based sprite-sheet playback through these entry
//! points: bind a `SpriteAnimationClip` (by asset UUID) with
//! `acacia_sprite_animator_play`, then `pause`/`resume`/`set_speed`
//! and poll `just_finished` / `current_frame`. The tick system
//! (`sprite_animator_tick_system`, `Phase::Update`) advances playback and the
//! sprites feature reads the resolved sprite at instance-emit time, so no
//! per-frame `SpriteRenderer.sprite` writes are needed from script.
//!
//! `play` routes the clip handle through the world's [`AssetServer`] so the
//! sprite clip handle participates in the catalog reference graph, the
//! same way `acacia_sprite_renderer_set_sprite`, which acacia-render2d
//! owns, resolves a `Sprite`. Unlike the sprite renderer setter, these entry points
//! **get-or-insert** the `SpriteAnimator` component, so a script can
//! attach playback to any live entity without authoring the component in the
//! scene first.
//!
//! `play_owned` is the tracked form of `play`. Its handle reads how the clip
//! ended through `query_playback`, in the vocabulary of
//! [`acacia_core::playback`], until `release_playback` or
//! `release_playback_owner` reclaims it.

pub(crate) const SPRITE_ANIMATOR_OVERLAY: &str = "acacia.animation2d.sprite_animator";
pub(crate) const MISSING_SPRITE_ANIMATOR: &str = "entity has no SpriteAnimator";

mod playback;
pub use playback::{
    acacia_sprite_animator_pause, acacia_sprite_animator_play, acacia_sprite_animator_resume,
    acacia_sprite_animator_seek, acacia_sprite_animator_set_clock, acacia_sprite_animator_set_speed,
};

mod queries;
pub use queries::{
    acacia_sprite_animator_current_frame, acacia_sprite_animator_get_clock, acacia_sprite_animator_is_playing,
    acacia_sprite_animator_just_finished, acacia_sprite_animator_progress, acacia_sprite_animator_time,
};

mod owned;
pub(crate) use owned::write_play_owned;
pub use owned::{
    acacia_sprite_animator_play_owned, acacia_sprite_animator_query_playback, acacia_sprite_animator_release_playback,
    acacia_sprite_animator_release_playback_owner, acacia_sprite_animator_stop_playback,
};

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;

pub mod commands;
mod registration;
pub use registration::register;

acacia_scripting_core::domain_ffi_exports! {
    domain: "acacia-animation2d-ffi",
    exports: [
        acacia_sprite_animator_play_owned,
        acacia_sprite_animator_stop_playback,
        acacia_sprite_animator_query_playback,
        acacia_sprite_animator_release_playback,
        acacia_sprite_animator_release_playback_owner,
        acacia_sprite_animator_play,
        acacia_sprite_animator_pause,
        acacia_sprite_animator_resume,
        acacia_sprite_animator_set_speed,
        acacia_sprite_animator_get_clock,
        acacia_sprite_animator_set_clock,
        acacia_sprite_animator_just_finished,
        acacia_sprite_animator_current_frame,
        acacia_sprite_animator_seek,
        acacia_sprite_animator_is_playing,
        acacia_sprite_animator_time,
        acacia_sprite_animator_progress,
    ],
}

#[cfg(test)]
#[path = "tests/catalog.rs"]
mod catalog_tests;

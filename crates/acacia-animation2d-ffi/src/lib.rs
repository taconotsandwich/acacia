//! FFI exports for the `Animator2D` 2D component.
//!
//! Scripts drive frame-based sprite-sheet playback through these entry
//! points: bind a `SpriteAnimationClip` (by asset UUID) with
//! `acacia_animator2d_play`, then `pause`/`resume`/`set_speed`
//! and poll `just_finished` / `current_frame`. The tick system
//! (`animator_2d_tick_system`, `Phase::Update`) advances playback and the
//! sprites feature reads the resolved sprite at instance-emit time, so no
//! per-frame `SpriteRenderer.sprite` writes are needed from script.
//!
//! `play` routes the clip handle through the world's [`AssetServer`] so the
//! sprite clip handle participates in the catalog reference graph, the
//! same way `acacia_sprite_renderer_set_sprite`, which acacia-render2d
//! owns, resolves a `Sprite`. Unlike the sprite renderer setter, these entry points
//! **get-or-insert** the `Animator2D` component, so a script can
//! attach playback to any live entity without authoring the component in the
//! scene first.
//!
//! `play_owned` is the tracked form of `play`. Its handle reads how the clip
//! ended through `query_playback`, in the vocabulary of
//! [`acacia_core::playback`], until `release_playback` or
//! `release_playback_owner` reclaims it.

pub(crate) const ANIMATOR2D_OVERLAY: &str = "acacia.animation2d.animator2d";
pub(crate) const MISSING_ANIMATOR2D: &str = "entity has no Animator2D";

mod playback;
pub use playback::{
    acacia_animator2d_pause, acacia_animator2d_play, acacia_animator2d_resume, acacia_animator2d_seek,
    acacia_animator2d_set_clock, acacia_animator2d_set_speed,
};

mod queries;
pub use queries::{
    acacia_animator2d_current_frame, acacia_animator2d_get_clock, acacia_animator2d_is_playing,
    acacia_animator2d_just_finished, acacia_animator2d_progress, acacia_animator2d_time,
};

mod owned;
pub(crate) use owned::write_play_owned;
pub use owned::{
    acacia_animator2d_play_owned, acacia_animator2d_query_playback, acacia_animator2d_release_playback,
    acacia_animator2d_release_playback_owner, acacia_animator2d_stop_playback,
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
        acacia_animator2d_play_owned,
        acacia_animator2d_stop_playback,
        acacia_animator2d_query_playback,
        acacia_animator2d_release_playback,
        acacia_animator2d_release_playback_owner,
        acacia_animator2d_play,
        acacia_animator2d_pause,
        acacia_animator2d_resume,
        acacia_animator2d_set_speed,
        acacia_animator2d_get_clock,
        acacia_animator2d_set_clock,
        acacia_animator2d_just_finished,
        acacia_animator2d_current_frame,
        acacia_animator2d_seek,
        acacia_animator2d_is_playing,
        acacia_animator2d_time,
        acacia_animator2d_progress,
    ],
}

#[cfg(test)]
#[path = "tests/catalog.rs"]
mod catalog_tests;

//! FFI exports for the `Animator2D` 2D component.
//!
//! Scripts drive frame-based sprite-sheet playback through these entry
//! points: bind a `SpriteAnimationClip` (by asset UUID) with
//! `acacia_animator2d_play`, then `pause`/`resume`/`set_speed`
//! and poll `just_finished` / `current_frame`. The tick system
//! (`animator2d_tick_system`, `Phase::Update`) advances playback and the
//! sprites feature reads the resolved sprite at instance-emit time, so no
//! per-frame `SpriteRenderer.sprite` writes are needed from script.
//!
//! `play` routes the clip handle through the world's [`AssetServer`] so the
//! sprite clip handle participates in the catalog reference graph, the
//! same way `acacia_render2d_sprite_renderer_set_sprite`, which acacia-render2d
//! owns, resolves a `Sprite`. Unlike the sprite renderer setter, these entry points
//! **get-or-insert** the `Animator2D` component, so a script can
//! attach playback to any live entity without authoring the component in the
//! scene first.

mod playback;
pub use playback::{
    acacia_animator2d_pause, acacia_animator2d_play, acacia_animator2d_resume,
    acacia_animator2d_set_speed,
};
pub(crate) use playback::{write_pause, write_play, write_resume, write_speed};

mod queries;
pub use queries::{acacia_animator2d_current_frame, acacia_animator2d_just_finished};

#[cfg(test)]
#[path = "../tests/ffi/animator2d/mod.rs"]
mod tests;

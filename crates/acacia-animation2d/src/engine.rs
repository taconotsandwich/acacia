//! Engine-internal API for `acacia-animation2d`.
//!
//! Hosts engine-only constructors, field accessors, and validation/apply
//! primitives used by loaders, editors, FFI bindings, and integration tests
//! without exposing non-script types on [`crate::script`].

use acacia_core::AssetId;
use acacia_loader::{AssetServer, Handle};
use acacia_render2d::sprite_asset::Sprite;

use crate::clip::SpriteAnimationClip;
use acacia_animation_core::{ClipTiming, PlaybackDirection};

#[cfg(feature = "render")]
use acacia_core::ClockId;
#[cfg(feature = "render")]
use acacia_core::playback::{PlaybackHandle, PlaybackTable};

#[cfg(feature = "render")]
use crate::animator::{SpriteAnimator, SpritePlayOptions, SpriteReplacement};

pub fn clip_new(
    frames: Vec<Handle<Sprite>>,
    frame_offsets: Vec<f32>,
    repeat_count: u32,
    direction: PlaybackDirection,
) -> SpriteAnimationClip {
    SpriteAnimationClip {
        frames,
        frame_offsets,
        repeat_count,
        direction,
    }
}

pub fn clip_frames(clip: &SpriteAnimationClip) -> &[Handle<Sprite>] {
    &clip.frames
}

pub fn clip_frame_offsets(clip: &SpriteAnimationClip) -> &[f32] {
    &clip.frame_offsets
}

pub fn clip_repeat_count(clip: &SpriteAnimationClip) -> u32 {
    clip.repeat_count
}

pub fn clip_direction(clip: &SpriteAnimationClip) -> PlaybackDirection {
    clip.direction
}

pub fn clip_traversal_duration(clip: &SpriteAnimationClip) -> f32 {
    clip.traversal_duration()
}

pub fn clip_cycle_duration(clip: &SpriteAnimationClip) -> f32 {
    clip.cycle_duration()
}

pub fn clip_frame_at(clip: &SpriteAnimationClip, time: f32) -> usize {
    clip.frame_at(time)
}

pub fn clip_timing(clip: &SpriteAnimationClip) -> ClipTiming {
    clip.timing()
}

/// The handle an animator plays clip `id` through. It is loaded through
/// `server`, so the asset graph tracks it like every other load, or is a bare
/// handle when the world has no server.
pub fn clip_handle(server: Option<&AssetServer>, id: AssetId) -> Handle<SpriteAnimationClip> {
    match server {
        Some(server) => server.load::<SpriteAnimationClip>(id),
        None => Handle::new(id),
    }
}

#[cfg(feature = "render")]
pub const fn sprite_replacement_from_raw(raw: u8) -> Option<SpriteReplacement> {
    SpriteReplacement::from_raw(raw)
}

#[cfg(feature = "render")]
pub fn animator_new(animation: Handle<SpriteAnimationClip>) -> SpriteAnimator {
    SpriteAnimator::new(animation)
}

#[cfg(feature = "render")]
pub fn animator_animation(animator: &SpriteAnimator) -> &Handle<SpriteAnimationClip> {
    animator.animation()
}

/// The frame `animator` shows, read through its own loader handle: for the
/// image that owns the asset server. `None` while the clip has not loaded.
#[cfg(feature = "render")]
pub fn animator_current_frame(animator: &SpriteAnimator) -> Option<usize> {
    animator.resolved_frame()
}

/// Playback progress in `[0, 1]`, read through the animator's own loader
/// handle: for the image that owns the asset server. `None` while the clip has
/// not loaded or when it has no duration.
#[cfg(feature = "render")]
pub fn animator_progress(animator: &SpriteAnimator) -> Option<f32> {
    animator.resolved_progress()
}

#[cfg(feature = "render")]
pub fn animator_current_sprite(animator: &SpriteAnimator) -> Option<Handle<Sprite>> {
    animator.current_sprite()
}

#[cfg(feature = "render")]
pub fn animator_clock_id(animator: &SpriteAnimator) -> ClockId {
    animator.clock_id()
}

#[cfg(feature = "render")]
pub fn animator_set_clock_id(animator: &mut SpriteAnimator, clock: ClockId) {
    animator.set_clock_id(clock);
}

#[cfg(feature = "render")]
pub fn animator_play(animator: &mut SpriteAnimator, animation: Handle<SpriteAnimationClip>) {
    animator.play_handle(animation);
}

#[cfg(feature = "render")]
pub fn animator_issue_playback(animator: &SpriteAnimator) -> PlaybackHandle {
    animator.issue_playback()
}

#[cfg(feature = "render")]
pub fn animator_play_owned(
    animator: &mut SpriteAnimator,
    animation: Handle<SpriteAnimationClip>,
    options: SpritePlayOptions,
) -> PlaybackHandle {
    animator.play_owned_handle(animation, options)
}

#[cfg(feature = "render")]
pub fn animator_play_owned_as(
    animator: &mut SpriteAnimator,
    handle: PlaybackHandle,
    animation: Handle<SpriteAnimationClip>,
    options: SpritePlayOptions,
) {
    animator.play_owned_as(handle, animation, options);
}

#[cfg(feature = "render")]
pub fn animator_playbacks(animator: &SpriteAnimator) -> &PlaybackTable {
    animator.playbacks()
}

#[cfg(feature = "render")]
pub fn animator_tick(animator: &mut SpriteAnimator, dt: f32) {
    animator.tick(dt);
}

#[cfg(feature = "render")]
pub fn check_speed(speed: f32) -> Result<f32, &'static str> {
    if speed.is_finite() {
        Ok(speed)
    } else {
        Err("sprite animation speed must be finite")
    }
}

#[cfg(feature = "render")]
pub fn apply_speed(animator: &mut SpriteAnimator, speed: f32) {
    animator.set_speed(speed);
}

#[cfg(feature = "render")]
pub fn check_seek(time: f32) -> Result<f32, &'static str> {
    if time.is_finite() {
        Ok(time)
    } else {
        Err("sprite animation seek time must be finite")
    }
}

#[cfg(feature = "render")]
pub fn apply_seek(animator: &mut SpriteAnimator, time: f32) {
    animator.seek(time);
}

#[cfg(feature = "render")]
pub fn check_clock(clock: &str) -> Result<ClockId, &'static str> {
    ClockId::new(clock).map_err(|_| "invalid clock name")
}

#[cfg(feature = "render")]
pub fn apply_clock(animator: &mut SpriteAnimator, clock: ClockId) {
    animator.set_clock_id(clock);
}

#[cfg(feature = "render")]
pub fn apply_pause(animator: &mut SpriteAnimator) {
    animator.pause();
}

#[cfg(feature = "render")]
pub fn apply_resume(animator: &mut SpriteAnimator) {
    animator.resume();
}

#[cfg(test)]
#[path = "tests/engine.rs"]
mod tests;

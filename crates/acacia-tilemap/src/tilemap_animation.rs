use acacia_animation2d::{
    playback_cycle_duration, playback_frame_at, playback_repeat_duration, PlaybackDirection,
};
use acacia_app::Time;
use acacia_core::{Asset, Resource};
use acacia_ecs::system::param::{Query, Res};
use acacia_ecs::{Active, Component};
use acacia_loader::Handle;
use glam::UVec2;

use crate::{TileData, Tilemap2D};

#[derive(Debug, Clone)]
pub struct TilemapAnimationFrame {
    tile_data: Handle<TileData>,
    size: UVec2,
}

impl TilemapAnimationFrame {
    pub fn new(tile_data: Handle<TileData>, size: UVec2) -> Self {
        Self { tile_data, size }
    }

    pub fn tile_data(&self) -> &Handle<TileData> {
        &self.tile_data
    }

    pub fn size(&self) -> UVec2 {
        self.size
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum AnimationClipError {
    Empty,
    DurationCountMismatch { frames: usize, durations: usize },
    InvalidDuration { frame: usize, duration: f32 },
    DurationOverflow,
}

impl std::fmt::Display for AnimationClipError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => f.write_str("AnimationClip must contain at least one frame"),
            Self::DurationCountMismatch { frames, durations } => write!(
                f,
                "AnimationClip has {frames} frames but {durations} frame durations"
            ),
            Self::InvalidDuration { frame, duration } => write!(
                f,
                "AnimationClip frame {frame} duration must be finite and greater than zero, got {duration}"
            ),
            Self::DurationOverflow => {
                f.write_str("AnimationClip playback duration must be finite")
            }
        }
    }
}

impl std::error::Error for AnimationClipError {}

#[derive(Debug, Clone)]
pub struct AnimationClip {
    frames: Vec<TilemapAnimationFrame>,
    frame_offsets: Vec<f32>,
    repeat_count: u32,
    direction: PlaybackDirection,
}

impl AnimationClip {
    pub fn new(
        frames: Vec<TilemapAnimationFrame>,
        frame_durations: Vec<f32>,
        repeat_count: u32,
        direction: PlaybackDirection,
    ) -> Result<Self, AnimationClipError> {
        if frames.is_empty() {
            return Err(AnimationClipError::Empty);
        }
        if frame_durations.len() != frames.len() {
            return Err(AnimationClipError::DurationCountMismatch {
                frames: frames.len(),
                durations: frame_durations.len(),
            });
        }
        let mut frame_offsets = Vec::with_capacity(frames.len() + 1);
        frame_offsets.push(0.0);
        let mut elapsed = 0.0;
        for (frame, duration) in frame_durations.into_iter().enumerate() {
            if !duration.is_finite() || duration <= 0.0 {
                return Err(AnimationClipError::InvalidDuration { frame, duration });
            }
            elapsed += duration;
            if !elapsed.is_finite() {
                return Err(AnimationClipError::DurationOverflow);
            }
            frame_offsets.push(elapsed);
        }
        playback_cycle_duration(&frame_offsets, direction)
            .ok_or(AnimationClipError::DurationOverflow)?;
        if repeat_count != 0
            && playback_repeat_duration(&frame_offsets, repeat_count, direction).is_none()
        {
            return Err(AnimationClipError::DurationOverflow);
        }
        Ok(Self {
            frames,
            frame_offsets,
            repeat_count,
            direction,
        })
    }

    pub fn frames(&self) -> &[TilemapAnimationFrame] {
        &self.frames
    }

    pub fn frame_offsets(&self) -> &[f32] {
        &self.frame_offsets
    }

    pub fn repeat_count(&self) -> u32 {
        self.repeat_count
    }

    pub fn direction(&self) -> PlaybackDirection {
        self.direction
    }

    pub fn traversal_duration(&self) -> f32 {
        *self
            .frame_offsets
            .last()
            .expect("validated tilemap animation has frame offsets")
    }

    pub fn playback_duration(&self) -> Option<f32> {
        playback_repeat_duration(&self.frame_offsets, self.repeat_count, self.direction)
    }

    pub fn cycle_duration(&self) -> f32 {
        playback_cycle_duration(&self.frame_offsets, self.direction)
            .expect("validated tilemap animation has a finite cycle duration")
    }

    pub fn frame_at(&self, time: f32) -> usize {
        playback_frame_at(time, &self.frame_offsets, self.repeat_count, self.direction)
            .expect("validated tilemap animation has at least one frame")
    }
}

impl Resource for AnimationClip {}
impl Asset for AnimationClip {
    const TYPE_NAME: &'static str = "acacia.tilemap.animationclip";
}

#[derive(Debug, Clone)]
pub struct TilemapAnimator {
    clip: Handle<AnimationClip>,
    time: f32,
    speed: f32,
    autoplay: bool,
    playing: bool,
    finished_pulse: bool,
}

impl Component for TilemapAnimator {
    fn name() -> &'static str {
        "TilemapAnimator"
    }
}

impl TilemapAnimator {
    pub fn new(clip: Handle<AnimationClip>) -> Self {
        Self {
            clip,
            time: 0.0,
            speed: 1.0,
            autoplay: false,
            playing: false,
            finished_pulse: false,
        }
    }

    pub fn play(&mut self, clip: Handle<AnimationClip>) {
        self.clip = clip;
        self.time = 0.0;
        self.playing = true;
        self.finished_pulse = false;
    }

    pub fn pause(&mut self) {
        self.playing = false;
    }

    pub fn resume(&mut self) {
        self.playing = true;
    }

    pub fn seek(&mut self, time: f32) {
        self.time = time;
        self.finished_pulse = false;
    }

    pub fn set_speed(&mut self, speed: f32) {
        self.speed = speed;
    }

    pub fn set_autoplay(&mut self, autoplay: bool) {
        self.autoplay = autoplay;
        self.playing = autoplay;
    }

    pub fn clip(&self) -> &Handle<AnimationClip> {
        &self.clip
    }

    pub fn time(&self) -> f32 {
        self.time
    }

    pub fn speed(&self) -> f32 {
        self.speed
    }

    pub fn autoplay(&self) -> bool {
        self.autoplay
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    pub fn just_finished(&self) -> bool {
        self.finished_pulse
    }

    pub fn current_frame(&self) -> Option<usize> {
        self.clip.get().map(|clip| clip.frame_at(self.time))
    }

    fn advance(&mut self, clip: &AnimationClip, dt: f32) {
        self.finished_pulse = false;
        if !self.playing || dt == 0.0 {
            return;
        }
        let advance = dt * self.speed;
        if advance == 0.0 {
            return;
        }
        match clip.playback_duration() {
            None => {
                let period = clip.cycle_duration();
                self.time = (self.time + advance).rem_euclid(period);
            }
            Some(duration) => {
                let current = self.time.clamp(0.0, duration);
                let next = current + advance;
                if advance > 0.0 && next >= duration {
                    self.time = duration;
                    self.playing = false;
                    self.finished_pulse = true;
                } else if advance < 0.0 && next <= 0.0 {
                    self.time = 0.0;
                    self.playing = false;
                    self.finished_pulse = true;
                } else {
                    self.time = next;
                }
            }
        }
    }
}

pub fn tilemap_animator_tick_system(
    mut animated: Query<'_, (&'static mut TilemapAnimator, &'static mut Tilemap2D), Active>,
    time: Option<Res<'_, Time>>,
) {
    let dt = time.map_or(0.0, |time| time.delta_secs());
    for (animator, tilemap) in animated.iter_mut() {
        let clip_handle = animator.clip.clone();
        let Some(clip) = clip_handle.get() else {
            animator.finished_pulse = false;
            continue;
        };
        animator.advance(&clip, dt);
        apply_selected_frame(animator, &clip, tilemap);
    }
}

fn apply_selected_frame(animator: &TilemapAnimator, clip: &AnimationClip, tilemap: &mut Tilemap2D) {
    let frame = &clip.frames[clip.frame_at(animator.time)];
    tilemap.set_tile_data_frame(frame.tile_data.clone(), frame.size);
}

#[cfg(test)]
#[path = "tests/tilemap_animation/mod.rs"]
mod tests;

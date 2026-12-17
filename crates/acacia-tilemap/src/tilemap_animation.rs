use acacia_animation2d::{
    ClipPlaybackCursor, ClipTiming, FrameOffsetsError, PlaybackDirection, build_frame_offsets, playback_cycle_duration,
    playback_frame_at, playback_repeat_duration,
};
use acacia_app::Time;
use acacia_core::{Asset, Resource};
use acacia_ecs::system::param::{Query, Res};
use acacia_ecs::{Active, Component, ComponentClone};
use acacia_loader::Handle;

use crate::{TileData2D, Tilemap2D};

/// One frame of an animated tilemap: the tile-data asset it shows, which
/// carries the frame's own cell bounds.
#[derive(Debug, Clone)]
pub struct TilemapAnimationFrame {
    tile_data: Handle<TileData2D>,
}

impl TilemapAnimationFrame {
    pub fn new(tile_data: Handle<TileData2D>) -> Self {
        Self { tile_data }
    }

    pub fn tile_data(&self) -> &Handle<TileData2D> {
        &self.tile_data
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum TilemapAnimationClipError {
    Empty,
    DurationCountMismatch { frames: usize, durations: usize },
    InvalidDuration { frame: usize, duration: f32 },
    DurationOverflow,
}

impl std::fmt::Display for TilemapAnimationClipError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => f.write_str("TilemapAnimationClip must contain at least one frame"),
            Self::DurationCountMismatch { frames, durations } => {
                write!(
                    f,
                    "TilemapAnimationClip has {frames} frames but {durations} frame durations"
                )
            }
            Self::InvalidDuration { frame, duration } => write!(
                f,
                "TilemapAnimationClip frame {frame} duration must be finite and greater than zero, got {duration}"
            ),
            Self::DurationOverflow => f.write_str("TilemapAnimationClip playback duration must be finite"),
        }
    }
}

impl std::error::Error for TilemapAnimationClipError {}

#[derive(Debug, Clone)]
pub struct TilemapAnimationClip {
    frames: Vec<TilemapAnimationFrame>,
    frame_offsets: Vec<f32>,
    repeat_count: u32,
    direction: PlaybackDirection,
}

impl TilemapAnimationClip {
    #[doc(hidden)]
    pub fn new(
        frames: Vec<TilemapAnimationFrame>,
        frame_durations: Vec<f32>,
        repeat_count: u32,
        direction: PlaybackDirection,
    ) -> Result<Self, TilemapAnimationClipError> {
        if frames.is_empty() {
            return Err(TilemapAnimationClipError::Empty);
        }
        if frame_durations.len() != frames.len() {
            return Err(TilemapAnimationClipError::DurationCountMismatch {
                frames: frames.len(),
                durations: frame_durations.len(),
            });
        }
        let frame_offsets =
            build_frame_offsets(&frame_durations, repeat_count, direction).map_err(|err| match err {
                FrameOffsetsError::InvalidDuration { frame, duration } => {
                    TilemapAnimationClipError::InvalidDuration { frame, duration }
                }
                FrameOffsetsError::Overflow => TilemapAnimationClipError::DurationOverflow,
            })?;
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

    #[doc(hidden)]
    pub fn frame_offsets(&self) -> &[f32] {
        &self.frame_offsets
    }

    #[doc(hidden)]
    pub fn repeat_count(&self) -> u32 {
        self.repeat_count
    }

    #[doc(hidden)]
    pub fn direction(&self) -> PlaybackDirection {
        self.direction
    }

    #[doc(hidden)]
    pub fn traversal_duration(&self) -> f32 {
        *self
            .frame_offsets
            .last()
            .expect("validated tilemap animation has frame offsets")
    }

    #[doc(hidden)]
    pub fn playback_duration(&self) -> Option<f32> {
        playback_repeat_duration(&self.frame_offsets, self.repeat_count, self.direction)
    }

    #[doc(hidden)]
    pub fn cycle_duration(&self) -> f32 {
        playback_cycle_duration(&self.frame_offsets, self.direction)
            .expect("validated tilemap animation has a finite cycle duration")
    }

    #[doc(hidden)]
    pub fn frame_at(&self, time: f32) -> usize {
        playback_frame_at(time, &self.frame_offsets, self.repeat_count, self.direction)
            .expect("validated tilemap animation has at least one frame")
    }

    fn timing(&self) -> ClipTiming {
        ClipTiming {
            traversal_duration: self.traversal_duration(),
            cycle_duration: self.cycle_duration(),
            playback_duration: self.playback_duration(),
        }
    }
}

impl Resource for TilemapAnimationClip {}
impl Asset for TilemapAnimationClip {
    const TYPE_NAME: &'static str = "acacia.tilemap.animationclip";
}

#[derive(Debug, Clone)]
pub struct TilemapAnimator {
    clip: Handle<TilemapAnimationClip>,
    time: f32,
    speed: f32,
    autoplay: bool,
    playing: bool,
    finished_pulse: bool,
}

impl Component for TilemapAnimator {
    const CLONE: ComponentClone<Self> = ComponentClone::copy();

    fn name() -> &'static str {
        "TilemapAnimator"
    }
}

impl TilemapAnimator {
    pub fn new(clip: Handle<TilemapAnimationClip>) -> Self {
        Self {
            clip,
            time: 0.0,
            speed: 1.0,
            autoplay: false,
            playing: false,
            finished_pulse: false,
        }
    }

    pub fn play(&mut self, clip: Handle<TilemapAnimationClip>) {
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

    pub fn clip(&self) -> &Handle<TilemapAnimationClip> {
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

    fn advance(&mut self, clip: &TilemapAnimationClip, dt: f32) {
        let _ = clip.timing().advance(
            ClipPlaybackCursor {
                time: &mut self.time,
                speed: self.speed,
                playing: &mut self.playing,
                finished_pulse: &mut self.finished_pulse,
            },
            dt,
        );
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

fn apply_selected_frame(animator: &TilemapAnimator, clip: &TilemapAnimationClip, tilemap: &mut Tilemap2D) {
    let frame = &clip.frames[clip.frame_at(animator.time)];
    tilemap.set_tile_data_frame(frame.tile_data.clone());
}

#[cfg(test)]
#[path = "tests/tilemap_animation/mod.rs"]
mod tests;

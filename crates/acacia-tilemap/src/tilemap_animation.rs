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
            Self::DurationCountMismatch { frames, durations } => write!(
                f,
                "TilemapAnimationClip has {frames} frames but {durations} frame durations"
            ),
            Self::InvalidDuration { frame, duration } => write!(
                f,
                "TilemapAnimationClip frame {frame} duration must be finite and greater than zero, got {duration}"
            ),
            Self::DurationOverflow => {
                f.write_str("TilemapAnimationClip playback duration must be finite")
            }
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
        let mut frame_offsets = Vec::with_capacity(frames.len() + 1);
        frame_offsets.push(0.0);
        let mut elapsed = 0.0;
        for (frame, duration) in frame_durations.into_iter().enumerate() {
            if !duration.is_finite() || duration <= 0.0 {
                return Err(TilemapAnimationClipError::InvalidDuration { frame, duration });
            }
            elapsed += duration;
            if !elapsed.is_finite() {
                return Err(TilemapAnimationClipError::DurationOverflow);
            }
            frame_offsets.push(elapsed);
        }
        playback_cycle_duration(&frame_offsets, direction)
            .ok_or(TilemapAnimationClipError::DurationOverflow)?;
        if repeat_count != 0
            && playback_repeat_duration(&frame_offsets, repeat_count, direction).is_none()
        {
            return Err(TilemapAnimationClipError::DurationOverflow);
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

impl Resource for TilemapAnimationClip {}
impl Asset for TilemapAnimationClip {
    const TYPE_NAME: &'static str = "TilemapAnimationClip";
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

fn apply_selected_frame(
    animator: &TilemapAnimator,
    clip: &TilemapAnimationClip,
    tilemap: &mut Tilemap2D,
) {
    let frame = &clip.frames[clip.frame_at(animator.time)];
    tilemap.set_tile_data_frame(frame.tile_data.clone(), frame.size);
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;

    fn frame(id: AssetId, width: u32) -> TilemapAnimationFrame {
        TilemapAnimationFrame::new(Handle::new(id), UVec2::new(width, 1))
    }

    fn clip(
        repeat_count: u32,
        direction: PlaybackDirection,
    ) -> (TilemapAnimationClip, [AssetId; 3]) {
        let ids = [AssetId::new(), AssetId::new(), AssetId::new()];
        let clip = TilemapAnimationClip::new(
            vec![frame(ids[0], 1), frame(ids[1], 2), frame(ids[2], 3)],
            vec![0.1, 0.2, 0.3],
            repeat_count,
            direction,
        )
        .unwrap();
        (clip, ids)
    }

    #[test]
    fn rejects_empty_and_invalid_frames() {
        assert_eq!(
            TilemapAnimationClip::new(Vec::new(), Vec::new(), 0, PlaybackDirection::Forward,)
                .unwrap_err(),
            TilemapAnimationClipError::Empty
        );
        let error = TilemapAnimationClip::new(
            vec![frame(AssetId::new(), 1)],
            vec![0.0],
            0,
            PlaybackDirection::Forward,
        )
        .unwrap_err();
        assert!(matches!(
            error,
            TilemapAnimationClipError::InvalidDuration { frame: 0, .. }
        ));
        assert_eq!(
            TilemapAnimationClip::new(
                vec![frame(AssetId::new(), 1)],
                Vec::new(),
                0,
                PlaybackDirection::Forward,
            )
            .unwrap_err(),
            TilemapAnimationClipError::DurationCountMismatch {
                frames: 1,
                durations: 0,
            }
        );
    }

    #[test]
    fn frame_selection_uses_canonical_variable_duration_semantics() {
        let (clip, _) = clip(0, PlaybackDirection::Forward);
        assert_eq!(clip.frame_at(0.05), 0);
        assert_eq!(clip.frame_at(0.15), 1);
        assert_eq!(clip.frame_at(0.35), 2);
        assert_eq!(clip.frame_at(0.65), 0);
    }

    #[test]
    fn reverse_and_ping_pong_reverse_start_at_last_frame() {
        let (reverse, _) = clip(0, PlaybackDirection::Reverse);
        let (ping_pong_reverse, _) = clip(0, PlaybackDirection::PingPongReverse);
        assert_eq!(reverse.frame_at(0.0), 2);
        assert_eq!(ping_pong_reverse.frame_at(0.0), 2);
    }

    #[test]
    fn ping_pong_repeat_counts_are_directional_traversals() {
        let frames = (0..4).map(|_| frame(AssetId::new(), 1)).collect();
        let ping_pong =
            TilemapAnimationClip::new(frames, vec![1.0; 4], 1, PlaybackDirection::PingPong)
                .unwrap();
        let sequence = (0..4)
            .map(|time| ping_pong.frame_at(time as f32))
            .collect::<Vec<_>>();
        assert_eq!(sequence, [0, 1, 2, 3]);
        assert_eq!(ping_pong.playback_duration(), Some(4.0));
        assert_eq!(ping_pong.frame_at(4.0), 3);

        let frames = (0..4).map(|_| frame(AssetId::new(), 1)).collect();
        let ping_pong =
            TilemapAnimationClip::new(frames, vec![1.0; 4], 2, PlaybackDirection::PingPong)
                .unwrap();
        let sequence = (0..7)
            .map(|time| ping_pong.frame_at(time as f32))
            .collect::<Vec<_>>();
        assert_eq!(sequence, [0, 1, 2, 3, 2, 1, 0]);
        assert_eq!(ping_pong.playback_duration(), Some(7.0));

        let frames = (0..4).map(|_| frame(AssetId::new(), 1)).collect();
        let reverse =
            TilemapAnimationClip::new(frames, vec![1.0; 4], 3, PlaybackDirection::PingPongReverse)
                .unwrap();
        let sequence = (0..10)
            .map(|time| reverse.frame_at(time as f32))
            .collect::<Vec<_>>();
        assert_eq!(sequence, [3, 2, 1, 0, 1, 2, 3, 2, 1, 0]);
        assert_eq!(reverse.playback_duration(), Some(10.0));
        assert_eq!(reverse.frame_at(10.0), 0);
    }

    #[test]
    fn finite_playback_stops_on_exact_final_frame() {
        let (clip, _) = clip(2, PlaybackDirection::PingPong);
        assert!((clip.playback_duration().unwrap() - 0.9).abs() < 1e-6);
        let handle = Handle::new(AssetId::new());
        handle.set_loading();
        handle.set_loaded(clip);
        let mut animator = TilemapAnimator::new(handle);
        animator.resume();
        let loaded = animator.clip.get().unwrap();
        animator.advance(&loaded, 1.0);
        assert!(!animator.is_playing());
        assert!(animator.just_finished());
        assert_eq!(animator.current_frame(), Some(0));
    }

    #[test]
    fn selection_updates_tile_data_and_dimensions_atomically() {
        let (clip, ids) = clip(0, PlaybackDirection::Forward);
        let clip_handle = Handle::new(AssetId::new());
        clip_handle.set_loading();
        clip_handle.set_loaded(clip.clone());
        let mut animator = TilemapAnimator::new(clip_handle);
        animator.seek(0.15);
        let mut tilemap = Tilemap2D::empty(
            Handle::new(AssetId::new()),
            Handle::new(ids[0]),
            UVec2::ONE,
            0,
            0,
        );

        apply_selected_frame(&animator, &clip, &mut tilemap);

        assert_eq!(tilemap.tile_data().id(), ids[1]);
        assert_eq!(tilemap.size(), UVec2::new(2, 1));
        assert_eq!(tilemap.tiles(), vec![crate::TileCell::EMPTY; 2]);
    }
}

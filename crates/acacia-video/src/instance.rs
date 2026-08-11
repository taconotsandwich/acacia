//! Live video playback state.

use std::collections::HashMap;

use acacia_core::Entity;
use acacia_ecs::Resource;
use acacia_loader::Handle;

use crate::clip::VideoClip;
use crate::events::VideoEventKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PlaybackState {
    #[default]
    Stopped,
    Playing,
    Paused,
}

/// Canvas entity plus DOM node index.
pub type SurfaceId = (Entity, u32);

#[derive(Debug, Clone)]
pub struct VideoPlayback {
    pub clip: Handle<VideoClip>,
    pub src: String,
    pub state: PlaybackState,
    pub looping: bool,
    pub speed: f32,
    pub clock: f64,
    pub audio_voice: Option<u32>,
    pub audio_start_samples: Option<u64>,
    pub audio_start_position: f64,
    pub audio_speed: f32,
    pub audio_looping: bool,
    pub audio_paused: bool,
    pub audio_pause_started: Option<u64>,
    pub audio_loop_index: u64,
    #[cfg(feature = "ui")]
    pub(crate) transient_asset: bool,
    #[cfg(feature = "ui")]
    pub(crate) started_emitted: bool,
}

impl VideoPlayback {
    pub fn new(clip: Handle<VideoClip>, src: String) -> Self {
        Self {
            clip,
            src,
            state: PlaybackState::Stopped,
            looping: false,
            speed: 1.0,
            clock: 0.0,
            audio_voice: None,
            audio_start_samples: None,
            audio_start_position: 0.0,
            audio_speed: 1.0,
            audio_looping: false,
            audio_paused: false,
            audio_pause_started: None,
            audio_loop_index: 0,
            #[cfg(feature = "ui")]
            transient_asset: false,
            #[cfg(feature = "ui")]
            started_emitted: false,
        }
    }

    pub fn advance(&mut self, dt: f64, duration: f64) -> Vec<VideoEventKind> {
        let mut events = Vec::new();
        let duration = finite_nonnegative_f64(duration);
        let dt = finite_nonnegative_f64(dt);
        let speed = finite_nonnegative_f32(self.speed);
        if !self.clock.is_finite() {
            self.clock = 0.0;
        }
        if self.state == PlaybackState::Playing && duration > 0.0 {
            self.clock += dt * f64::from(speed);
            if self.clock >= duration {
                if self.looping {
                    self.clock = self.clock.rem_euclid(duration);
                    events.push(VideoEventKind::Looped);
                } else {
                    self.clock = duration;
                    self.state = PlaybackState::Stopped;
                    events.push(VideoEventKind::Ended);
                }
            }
        }
        events
    }

    pub fn advance_synced(
        &mut self,
        master_seconds: Option<f64>,
        dt: f64,
        duration: f64,
    ) -> Vec<VideoEventKind> {
        let duration = finite_nonnegative_f64(duration);
        let Some(master) = master_seconds.filter(|value| value.is_finite()) else {
            return self.advance(dt, duration);
        };

        let mut events = Vec::new();
        if self.state == PlaybackState::Playing && duration > 0.0 {
            if self.looping {
                let loop_index = (master / duration).floor().max(0.0) as u64;
                if loop_index > self.audio_loop_index {
                    events.push(VideoEventKind::Looped);
                }
                self.audio_loop_index = loop_index;
                self.clock = master.rem_euclid(duration);
            } else if master >= duration {
                self.clock = duration;
                self.state = PlaybackState::Stopped;
                events.push(VideoEventKind::Ended);
            } else {
                self.clock = master.max(0.0);
            }
        }
        events
    }

    pub fn seek(&mut self, seconds: f64, duration: f64) {
        if !seconds.is_finite() {
            return;
        }
        let duration = finite_nonnegative_f64(duration);
        self.clock = if duration > 0.0 {
            seconds.clamp(0.0, duration)
        } else {
            0.0
        };
        self.audio_loop_index = 0;
    }

    pub fn progress(&self, duration: f64) -> f64 {
        let duration = finite_nonnegative_f64(duration);
        if duration > 0.0 {
            finite_nonnegative_f64(self.clock / duration).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

fn finite_nonnegative_f64(value: f64) -> f64 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

fn finite_nonnegative_f32(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

/// All live UI video playbacks and their drainable lifecycle events.
pub struct VideoState {
    pub playbacks: HashMap<SurfaceId, VideoPlayback>,
    pub events: Vec<crate::events::VideoEvent>,
}

impl Resource for VideoState {}

impl VideoState {
    pub fn new() -> Self {
        Self {
            playbacks: HashMap::new(),
            events: Vec::new(),
        }
    }
}

impl Default for VideoState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;

    fn playback() -> VideoPlayback {
        VideoPlayback::new(Handle::new(AssetId::new()), "clip.webm".into())
    }

    #[test]
    fn stopped_playback_does_not_advance() {
        let mut playback = playback();
        assert!(playback.advance(0.05, 0.3).is_empty());
        assert_eq!(playback.clock, 0.0);
    }

    #[test]
    fn speed_scales_playback_clock() {
        let mut playback = playback();
        playback.state = PlaybackState::Playing;
        playback.speed = 2.0;
        playback.advance(0.1, 0.4);
        assert!((playback.clock - 0.2).abs() < 1e-9);
    }

    #[test]
    fn non_looping_playback_ends_and_clamps() {
        let mut playback = playback();
        playback.state = PlaybackState::Playing;
        assert_eq!(playback.advance(0.5, 0.2), vec![VideoEventKind::Ended]);
        assert_eq!(playback.state, PlaybackState::Stopped);
        assert!((playback.clock - 0.2).abs() < 1e-9);
    }

    #[test]
    fn looping_playback_wraps_and_reports() {
        let mut playback = playback();
        playback.state = PlaybackState::Playing;
        playback.looping = true;
        assert_eq!(playback.advance(0.25, 0.2), vec![VideoEventKind::Looped]);
        assert!((playback.clock - 0.05).abs() < 1e-9);
    }

    #[test]
    fn seek_clamps_without_changing_transport() {
        let mut playback = playback();
        playback.seek(-5.0, 0.3);
        assert_eq!(playback.clock, 0.0);
        playback.seek(0.15, 0.3);
        assert!((playback.clock - 0.15).abs() < 1e-9);
        playback.seek(99.0, 0.3);
        assert!((playback.clock - 0.3).abs() < 1e-9);
        assert_eq!(playback.state, PlaybackState::Stopped);
    }

    #[test]
    fn non_finite_transport_inputs_do_not_poison_the_clock() {
        let mut playback = playback();
        playback.state = PlaybackState::Playing;
        playback.speed = f32::NAN;
        playback.advance(f64::INFINITY, 0.3);
        assert_eq!(playback.clock, 0.0);
        playback.seek(f64::NAN, 0.3);
        assert_eq!(playback.clock, 0.0);
        playback.advance_synced(Some(f64::NAN), 0.1, 0.3);
        assert_eq!(playback.clock, 0.0);
    }

    #[test]
    fn synced_playback_follows_audio_master() {
        let mut playback = playback();
        playback.state = PlaybackState::Playing;
        playback.advance_synced(Some(0.25), 10.0, 0.4);
        assert!((playback.clock - 0.25).abs() < 1e-9);
    }

    #[test]
    fn synced_loop_reports_crossed_boundary() {
        let mut playback = playback();
        playback.state = PlaybackState::Playing;
        playback.looping = true;
        assert_eq!(
            playback.advance_synced(Some(0.45), 0.0, 0.2),
            vec![VideoEventKind::Looped]
        );
        assert!((playback.clock - 0.05).abs() < 1e-9);
        assert!(playback.advance_synced(Some(0.46), 0.0, 0.2).is_empty());
    }
}

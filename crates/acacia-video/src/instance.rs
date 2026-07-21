//! Live playback state.
//!
//! A [`VideoPlayback`] holds the per-surface clock and selected frame; the
//! [`VideoState`] resource owns all live playbacks keyed by the UI node that
//! drives them. The decode-and-bake clip lives behind a [`Handle`], so the
//! resource stays cheap to clone-free borrow each frame.

use std::collections::HashMap;

use acacia_core::Entity;
use acacia_ecs::Resource;
use acacia_loader::Handle;
use serde::{Deserialize, Serialize};

use crate::clip::VideoClip;
use crate::decode::frame_index_at;
use crate::events::VideoEventKind;

/// Playback transport state.
// `repr(u8)` pins the discriminants (0/1/2) since they cross the C# FFI boundary
// as a `u8`. `serde` round-trips it (as the variant name) because it is an
// authored field of `VideoPlayer` (`desired_state`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(u8)]
pub enum PlaybackState {
    #[default]
    Stopped = 0,
    Playing = 1,
    Paused = 2,
}

/// Identifies the UI `<Video>` node a playback is bound to: the canvas entity
/// plus the DOM node index. Stable until the canvas markup is rebuilt.
pub type SurfaceId = (Entity, u32);

/// One live video playback driving one surface.
#[derive(Debug, Clone)]
pub struct VideoPlayback {
    /// Handle to the decoded clip.
    pub clip: Handle<VideoClip>,
    /// The `src` string that produced `clip`, so a changed `src` can be detected.
    pub src: String,
    pub state: PlaybackState,
    pub looping: bool,
    pub speed: f32,
    /// Current playback position in seconds.
    pub clock: f64,
    /// Index of the frame currently selected for presentation.
    pub current_index: usize,
    /// Mixer voice id for this video's audio track, if routed to the audio
    /// engine. Plain `u32` so this module stays free of the audio crate.
    pub audio_voice: Option<u32>,
    /// Master-clock sample count at which this video's audio started, used to
    /// derive per-video elapsed time for A/V sync.
    pub audio_start_samples: Option<u64>,
    /// Whether the routed audio voice is currently paused (avoids re-sending
    /// pause/resume commands every frame).
    pub audio_paused: bool,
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
            current_index: 0,
            audio_voice: None,
            audio_start_samples: None,
            audio_paused: false,
        }
    }

    /// Advance the playback clock by `dt` seconds against `clip`, updating the
    /// selected frame and returning any lifecycle events that fired.
    ///
    /// Does nothing while not [`PlaybackState::Playing`], except keeping the
    /// selected frame consistent with the current clock.
    pub fn advance(&mut self, dt: f64, clip: &VideoClip) -> Vec<VideoEventKind> {
        let mut events = Vec::new();
        let duration = clip.duration;

        if self.state == PlaybackState::Playing && duration > 0.0 {
            self.clock += dt * f64::from(self.speed.max(0.0));
            if self.clock >= duration {
                if self.looping {
                    let wraps = (self.clock / duration).floor();
                    self.clock -= wraps * duration;
                    events.push(VideoEventKind::Looped);
                } else {
                    self.clock = duration;
                    self.state = PlaybackState::Stopped;
                    events.push(VideoEventKind::Ended);
                }
            }
        }

        if let Some(frames) = clip.frames() {
            self.current_index = frame_index_at(frames, self.clock);
        }
        events
    }

    /// Advance against an external master clock (the audio sample clock) when
    /// `master_seconds` is `Some`, so the presented frame can never drift from
    /// the sound. Falls back to the monotonic [`Self::advance`] when there is no
    /// audio master.
    pub fn advance_synced(
        &mut self,
        master_seconds: Option<f64>,
        dt: f64,
        clip: &VideoClip,
    ) -> Vec<VideoEventKind> {
        let Some(master) = master_seconds else {
            return self.advance(dt, clip);
        };
        let mut events = Vec::new();
        let duration = clip.duration;
        if self.state == PlaybackState::Playing && duration > 0.0 {
            if self.looping {
                // The audio voice loops; the master time keeps climbing, so the
                // video position is the master modulo the clip duration.
                self.clock = master.rem_euclid(duration);
            } else if master >= duration {
                self.clock = duration;
                self.state = PlaybackState::Stopped;
                events.push(VideoEventKind::Ended);
            } else {
                self.clock = master.max(0.0);
            }
        }
        if let Some(frames) = clip.frames() {
            self.current_index = frame_index_at(frames, self.clock);
        }
        events
    }

    /// Seek to `secs` (clamped to `[0, clip.duration]`), updating the clock and
    /// selected frame. Does not change transport state or emit events — seeking
    /// is a reposition, not a lifecycle transition.
    pub fn seek(&mut self, secs: f64, clip: &VideoClip) {
        self.clock = if clip.duration > 0.0 {
            secs.clamp(0.0, clip.duration)
        } else {
            0.0
        };
        if let Some(frames) = clip.frames() {
            self.current_index = frame_index_at(frames, self.clock);
        }
    }

    /// Playback position as a fraction in `0.0..=1.0` (0.0 for a zero-duration
    /// clip).
    pub fn progress(&self, clip: &VideoClip) -> f64 {
        if clip.duration > 0.0 {
            (self.clock / clip.duration).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

/// ECS resource: all live video playbacks plus a drained-each-frame event log.
///
/// Each playback presents to its own UI texture slot (keyed by `SurfaceId`), so
/// any number of `<Video>` elements can be on screen at once.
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
    use crate::clip::VideoSource;
    use crate::decode::{VideoCodec, VideoFrame};
    use acacia_core::AssetId;

    fn clip(n: usize, frame_secs: f64) -> VideoClip {
        let frames: Vec<VideoFrame> = (0..n)
            .map(|i| VideoFrame {
                rgba: vec![0u8; 4],
                width: 1,
                height: 1,
                pts: i as f64 * frame_secs,
                duration: frame_secs,
            })
            .collect();
        VideoClip {
            duration: n as f64 * frame_secs,
            width: 1,
            height: 1,
            frame_rate: (1.0 / frame_secs) as f32,
            codec: VideoCodec::Gif,
            frame_count: frames.len(),
            source: VideoSource::Eager(frames.into()),
            audio: None,
        }
    }

    fn playback() -> VideoPlayback {
        VideoPlayback::new(Handle::new(AssetId::new()), "test.gif".into())
    }

    #[test]
    fn stopped_playback_does_not_advance() {
        let c = clip(3, 0.1);
        let mut p = playback();
        let events = p.advance(0.05, &c);
        assert!(events.is_empty());
        assert_eq!(p.clock, 0.0);
        assert_eq!(p.current_index, 0);
    }

    #[test]
    fn playing_advances_clock_and_selects_frame() {
        let c = clip(3, 0.1); // duration 0.3
        let mut p = playback();
        p.state = PlaybackState::Playing;
        p.advance(0.15, &c);
        assert!((p.clock - 0.15).abs() < 1e-9);
        assert_eq!(p.current_index, 1);
    }

    #[test]
    fn speed_scales_advance() {
        let c = clip(4, 0.1);
        let mut p = playback();
        p.state = PlaybackState::Playing;
        p.speed = 2.0;
        p.advance(0.1, &c);
        assert!((p.clock - 0.2).abs() < 1e-9);
        assert_eq!(p.current_index, 2);
    }

    #[test]
    fn non_looping_ends_and_clamps() {
        let c = clip(2, 0.1); // duration 0.2
        let mut p = playback();
        p.state = PlaybackState::Playing;
        let events = p.advance(0.5, &c);
        assert_eq!(events, vec![VideoEventKind::Ended]);
        assert_eq!(p.state, PlaybackState::Stopped);
        assert!((p.clock - 0.2).abs() < 1e-9);
        assert_eq!(p.current_index, 1); // last frame
    }

    #[test]
    fn looping_wraps_and_reports() {
        let c = clip(2, 0.1); // duration 0.2
        let mut p = playback();
        p.state = PlaybackState::Playing;
        p.looping = true;
        let events = p.advance(0.25, &c);
        assert_eq!(events, vec![VideoEventKind::Looped]);
        assert_eq!(p.state, PlaybackState::Playing);
        assert!((p.clock - 0.05).abs() < 1e-9);
        assert_eq!(p.current_index, 0);
    }

    #[test]
    fn seek_clamps_and_selects_frame() {
        let c = clip(3, 0.1); // duration 0.3
        let mut p = playback();
        p.seek(-5.0, &c);
        assert_eq!(p.clock, 0.0);
        assert_eq!(p.current_index, 0);
        p.seek(0.15, &c);
        assert!((p.clock - 0.15).abs() < 1e-9);
        assert_eq!(p.current_index, 1);
        p.seek(99.0, &c);
        assert!((p.clock - 0.3).abs() < 1e-9);
        assert_eq!(p.current_index, 2); // clamped to last frame
    }

    #[test]
    fn seek_does_not_change_state_or_emit() {
        let c = clip(3, 0.1);
        let mut p = playback();
        assert_eq!(p.state, PlaybackState::Stopped);
        p.seek(0.2, &c); // returns () — no events, no state change
        assert_eq!(p.state, PlaybackState::Stopped);
    }

    #[test]
    fn progress_is_fraction() {
        let c = clip(2, 0.1); // duration 0.2
        let mut p = playback();
        p.seek(0.1, &c);
        assert!((p.progress(&c) - 0.5).abs() < 1e-9);
        let empty = clip(0, 0.1); // zero duration
        assert_eq!(p.progress(&empty), 0.0);
    }

    #[test]
    fn synced_follows_master_regardless_of_dt() {
        let c = clip(4, 0.1); // duration 0.4
        let mut a = playback();
        a.state = PlaybackState::Playing;
        let mut b = playback();
        b.state = PlaybackState::Playing;
        // Same master time, wildly different dt -> identical position.
        a.advance_synced(Some(0.25), 0.001, &c);
        b.advance_synced(Some(0.25), 0.5, &c);
        assert!((a.clock - 0.25).abs() < 1e-9);
        assert_eq!(a.clock, b.clock);
        assert_eq!(a.current_index, 2);
    }

    #[test]
    fn synced_falls_back_to_dt_without_master() {
        let c = clip(3, 0.1);
        let mut p = playback();
        p.state = PlaybackState::Playing;
        p.advance_synced(None, 0.15, &c);
        assert!((p.clock - 0.15).abs() < 1e-9);
        assert_eq!(p.current_index, 1);
    }

    #[test]
    fn synced_non_looping_ends_past_duration() {
        let c = clip(2, 0.1); // duration 0.2
        let mut p = playback();
        p.state = PlaybackState::Playing;
        let events = p.advance_synced(Some(0.5), 0.0, &c);
        assert_eq!(events, vec![VideoEventKind::Ended]);
        assert_eq!(p.state, PlaybackState::Stopped);
        assert_eq!(p.current_index, 1);
    }

    #[test]
    fn synced_looping_wraps_via_master() {
        let c = clip(2, 0.1); // duration 0.2
        let mut p = playback();
        p.state = PlaybackState::Playing;
        p.looping = true;
        // Master at 0.45s -> wrapped to 0.05s, frame 0, still playing.
        p.advance_synced(Some(0.45), 0.0, &c);
        assert!((p.clock - 0.05).abs() < 1e-9);
        assert_eq!(p.state, PlaybackState::Playing);
        assert_eq!(p.current_index, 0);
    }
}

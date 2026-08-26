//! Live video playback state.

use std::collections::HashMap;
use std::sync::Arc;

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

/// Which `<video>` element a playback belongs to, within one canvas.
///
/// An authored `id` survives document edits and hot reloads; a DOM index does
/// not -- insert a sibling above a `<video>` and the index moves under an
/// element nobody touched, so the playback follows the wrong node. Elements
/// carrying an `id` are keyed by it, and position is only the fallback for
/// elements that do not.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum ElementIdentity {
    Authored(Arc<str>),
    Position(u32),
}

/// Opaque identity of one video surface: a canvas entity plus the element.
///
/// The representation is deliberately private. Callers name a surface through
/// the constructors and compare the results; nothing outside this crate should
/// be able to synthesise one from a DOM index it happens to hold.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct VideoSurfaceId {
    entity: Entity,
    element: ElementIdentity,
}

impl VideoSurfaceId {
    /// Key by the element's authored `id`. Stable across reorder and reload.
    pub fn authored(entity: Entity, id: &str) -> Self {
        Self {
            entity,
            element: ElementIdentity::Authored(Arc::from(id)),
        }
    }

    /// Key by DOM position, for an element that carries no authored `id`.
    pub fn positional(entity: Entity, dom_index: u32) -> Self {
        Self {
            entity,
            element: ElementIdentity::Position(dom_index),
        }
    }

    /// The canvas the surface lives on.
    pub fn entity(&self) -> Entity {
        self.entity
    }

    /// Whether this identity survives a document edit. `false` means the
    /// element carries no authored `id` and is keyed by its position, so
    /// reordering the document moves the playback with the index.
    pub fn is_stable(&self) -> bool {
        matches!(self.element, ElementIdentity::Authored(_))
    }
}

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
    pub playbacks: HashMap<VideoSurfaceId, VideoPlayback>,
    pub events: crate::events::VideoEventQueue,
}

impl Resource for VideoState {}

impl VideoState {
    pub fn new() -> Self {
        Self {
            playbacks: HashMap::new(),
            events: crate::events::VideoEventQueue::new(),
        }
    }
}

impl Default for VideoState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "tests/instance/mod.rs"]
mod tests;

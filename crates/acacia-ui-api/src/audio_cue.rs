//! Audio-backend-neutral declarative UI audio cue source and port contract.

use acacia_core::{AssetId, Entity};
use serde::{Deserialize, Serialize};

use crate::{UiEventId, UiEventPhase};

/// Audio asset referenced by a declarative UI audio cue
/// (`none | url("...") | url("asset:<uuid>")`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AudioCueSource {
    /// No audio cue.
    #[default]
    None,
    /// A project/asset key or URL string.
    Url(String),
    /// A resolved asset identifier.
    Asset(AssetId),
}

impl AudioCueSource {
    /// Whether this source names no asset.
    pub fn is_none(&self) -> bool {
        matches!(self, Self::None) || matches!(self, Self::Url(url) if url.is_empty())
    }
}

/// One resolved UI audio cue dispatch emitted by `acacia-ui-mount` and handled
/// by whichever audio backend attaches to [`UiAudioCuePlayer`].
#[derive(Clone, Copy, Debug)]
pub struct UiAudioCueRequest<'a> {
    pub canvas: Entity,
    pub node: u32,
    pub event: UiEventId,
    pub phase: UiEventPhase,
    pub source: &'a AudioCueSource,
    pub volume: f32,
}

/// Port interface fulfilled by an audio package or composition root (such as `acacia-audio`).
#[cfg(feature = "ecs")]
pub trait UiAudioCuePort: Send + Sync {
    /// Play or trigger the resolved cue source with `request.volume`.
    fn play(&mut self, world: &acacia_ecs::World, request: UiAudioCueRequest<'_>);
}

/// ECS resource holding the optional audio cue port and incremental stream cursor.
#[cfg(feature = "ecs")]
#[derive(Default)]
pub struct UiAudioCuePlayer {
    port: Option<Box<dyn UiAudioCuePort>>,
    cursor: u64,
}

#[cfg(feature = "ecs")]
impl acacia_ecs::Resource for UiAudioCuePlayer {}

#[cfg(feature = "ecs")]
impl UiAudioCuePlayer {
    /// Creates an empty player whose system is a graceful no-op until a port is attached.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a player wired with `port`.
    pub fn with_port(port: impl UiAudioCuePort + 'static) -> Self {
        Self {
            port: Some(Box::new(port)),
            cursor: 0,
        }
    }

    /// Attaches or replaces the cue playback port.
    pub fn set_port(&mut self, port: impl UiAudioCuePort + 'static) {
        self.port = Some(Box::new(port));
    }

    /// Removes the attached port so subsequent UI cues become no-ops.
    pub fn clear_port(&mut self) {
        self.port = None;
    }

    /// Whether an audio backend port is currently attached.
    pub fn has_port(&self) -> bool {
        self.port.is_some()
    }

    /// Sequence cursor of the next unread event in `EngineEventQueue`.
    pub fn cursor(&self) -> u64 {
        self.cursor
    }

    /// Advances the stored cursor for the next unread event sequence.
    pub fn set_cursor(&mut self, cursor: u64) {
        self.cursor = cursor;
    }

    /// Invokes the attached port with `request`, or does nothing when no port is attached.
    pub fn play(&mut self, world: &acacia_ecs::World, request: UiAudioCueRequest<'_>) {
        if let Some(port) = self.port.as_deref_mut() {
            port.play(world, request);
        }
    }
}

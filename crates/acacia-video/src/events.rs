//! Playback lifecycle events.
//!
//! For the foundational slice these are collected into a simple queue on
//! [`crate::instance::VideoState`] (mirroring `UiEventQueue`), rather than
//! routed through the ECS event system. A consumer (game code, or a future C#
//! bridge) can drain them each frame.

use acacia_core::Entity;

/// What happened to a playing video.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VideoEventKind {
    /// Playback started from a stopped state.
    Started,
    /// A non-looping clip reached its end and stopped.
    Ended,
    /// A looping clip wrapped back to the start.
    Looped,
    /// Playback failed (decode/load error). Carries a message.
    Error(String),
}

/// A lifecycle event addressed to the UI `<Video>` node that produced it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoEvent {
    pub entity: Entity,
    pub dom_index: u32,
    pub kind: VideoEventKind,
}

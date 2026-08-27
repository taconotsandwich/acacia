//! Playback lifecycle events.
//!
//! For the foundational slice these are collected into a bounded queue on
//! [`crate::instance::VideoState`] (mirroring `UiEventQueue`), rather than
//! routed through the ECS event system. Native and managed consumers drain
//! them each frame.

use std::collections::VecDeque;

use acacia_core::Entity;

use crate::error::PlaybackError;
use crate::instance::VideoSurfaceId;

/// What happened to a playing video.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VideoEventKind {
    /// Playback started from a stopped state.
    Started,
    /// A non-looping clip reached its end and stopped.
    Ended,
    /// A looping clip wrapped back to the start.
    Looped,
    /// Playback failed. Carries a category a game can branch on, the text,
    /// and the backend that produced it when one did.
    Error(PlaybackError),
}

impl VideoEventKind {
    fn is_error(&self) -> bool {
        matches!(self, Self::Error(_))
    }

    /// Whether repeating this kind back-to-back on one surface says anything
    /// the previous one did not.
    ///
    /// `Started` and `Ended` describe a transport state, so a second identical
    /// one is noise. `Looped` counts wraps and `Error` carries a distinct
    /// failure, so neither collapses.
    fn collapses_when_repeated(&self) -> bool {
        matches!(self, Self::Started | Self::Ended)
    }
}

/// A lifecycle event addressed to the UI `<Video>` node that produced it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoEvent {
    /// Which surface the event belongs to.
    ///
    /// This is the identity, and it is what decides whether two events
    /// describe the same playback.
    pub surface: VideoSurfaceId,
    /// Where the element sat in its document when the event was raised.
    ///
    /// A locator for reaching the node, never an identity: an authored element
    /// keeps one surface across a reorder while this number moves under it.
    /// Coalescing must not consult it -- see `same_surface`.
    ///
    /// The managed ABI publishes this as the only surface identity it has,
    /// which the transport API still owes a stable replacement.
    pub dom_index: u32,
    pub kind: VideoEventKind,
}

impl VideoEvent {
    /// The canvas the event's surface lives on.
    pub fn entity(&self) -> Entity {
        self.surface.entity()
    }

    fn same_surface(&self, other: &Self) -> bool {
        self.surface == other.surface
    }
}

/// How many events the queue holds before it starts dropping.
///
/// The managed bridge drains this every frame. When nothing drains it -- no
/// script host attached, or one that stopped calling -- this bound is what
/// keeps the queue from growing without limit.
pub const VIDEO_EVENT_CAPACITY: usize = 1024;

/// Bounded lifecycle event queue with an explicit overflow policy.
///
/// Overflow drops the *oldest non-error* event, falling back to the oldest
/// event only when every queued event is an error. Errors are the events a
/// consumer cannot reconstruct from later state, so a burst of routine
/// transport events must not push them out.
#[derive(Debug)]
pub struct VideoEventQueue {
    events: VecDeque<VideoEvent>,
    capacity: usize,
    dropped: u64,
}

impl VideoEventQueue {
    pub fn new() -> Self {
        Self::with_capacity(VIDEO_EVENT_CAPACITY)
    }

    /// A queue holding at most `capacity` events. A zero capacity is raised to
    /// one so that the newest event -- in particular a terminal error -- is
    /// always observable.
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            events: VecDeque::new(),
            capacity: capacity.max(1),
            dropped: 0,
        }
    }

    /// Queue an event, collapsing it against the most recent event for the
    /// same surface and evicting under the overflow policy when full.
    pub fn push(&mut self, event: VideoEvent) {
        if self.is_repeat_of_latest_for_surface(&event) {
            return;
        }
        if self.events.len() >= self.capacity {
            self.evict_one();
        }
        self.events.push_back(event);
    }

    /// Remove and return up to `count` events, oldest first.
    pub fn drain_front(
        &mut self,
        count: usize,
    ) -> std::collections::vec_deque::Drain<'_, VideoEvent> {
        let count = count.min(self.events.len());
        self.events.drain(0..count)
    }

    pub fn iter(&self) -> impl Iterator<Item = &VideoEvent> {
        self.events.iter()
    }

    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// How many events overflow has discarded over this queue's lifetime.
    ///
    /// Non-zero means a consumer is draining too slowly to see every event,
    /// which is otherwise invisible.
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    fn is_repeat_of_latest_for_surface(&self, event: &VideoEvent) -> bool {
        if !event.kind.collapses_when_repeated() {
            return false;
        }
        self.events
            .iter()
            .rev()
            .find(|queued| queued.same_surface(event))
            .is_some_and(|latest| latest.kind == event.kind)
    }

    fn evict_one(&mut self) {
        let index = self
            .events
            .iter()
            .position(|event| !event.kind.is_error())
            .unwrap_or(0);
        self.events.remove(index);
        self.dropped = self.dropped.saturating_add(1);
    }
}

impl Default for VideoEventQueue {
    fn default() -> Self {
        Self::new()
    }
}

impl<'a> IntoIterator for &'a VideoEventQueue {
    type Item = &'a VideoEvent;
    type IntoIter = std::collections::vec_deque::Iter<'a, VideoEvent>;

    fn into_iter(self) -> Self::IntoIter {
        self.events.iter()
    }
}

#[cfg(test)]
#[path = "tests/events/mod.rs"]
mod tests;

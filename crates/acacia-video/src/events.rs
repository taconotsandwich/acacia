//! Playback lifecycle events.
//!
//! Events raised on [`crate::instance::VideoState`] are flushed into ECS
//! `Events<VideoEvent>` and the unified [`acacia_events::EngineEventQueue`].

use std::collections::VecDeque;

use acacia_core::Entity;
use acacia_events::{EngineEventQueue, EventDraft, EventId, EventPhase};

use crate::error::VideoPlaybackError;
use crate::instance::VideoSurface;

/// Version of the script-visible video event discriminant table.
pub const VIDEO_EVENT_DISCRIMINANTS_VERSION: u32 = 0;

/// What happened to a playing video.
///
/// A failure carries its reason in [`VideoEvent::error`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
#[non_exhaustive]
pub enum VideoEventKind {
    /// The transport began playing, from stopped or from paused.
    Started = 0,
    /// A non-looping clip reached its end and stopped.
    Ended = 1,
    /// A looping clip wrapped back to the start.
    Looped = 2,
    /// Playback failed. [`VideoEvent::error`] says why.
    Error = 3,
    /// A source began loading on this surface. Its generation is the event's.
    SourceLoading = 4,
    /// The clip this surface was showing was torn down, because the source
    /// changed or was cleared. The generation is the one that ended.
    ///
    /// A source that failed to load never reaches this: nothing was showing,
    /// and the failure already said so.
    SourceReplaced = 5,
    /// A frame is presentable where none was -- the first of a source, the
    /// first after a seek, or the first after a stall.
    Ready = 6,
    /// The transport is holding the frame it was showing.
    Paused = 7,
    /// The transport stopped and the position reset to zero. Accompanies
    /// [`Self::Ended`], which says why that particular stop happened.
    Stopped = 8,
    /// The frame at a seek target is presentable. Only a seek a caller asked
    /// for raises this; a clip restarting from its end repositions too, and a
    /// game that did not ask has no completion to hear about.
    SeekCompleted = 9,
    /// The transport is playing and there is no frame to show. Raised only once
    /// a source has shown something: before that the surface is loading, which
    /// [`Self::SourceLoading`] already said.
    Stalled = 10,
}

impl VideoEventKind {
    /// The value this kind travels as across the ABI.
    ///
    /// The discriminants are written out, so inserting a kind renumbers none.
    pub(crate) fn code_internal(self) -> u8 {
        self as u8
    }

    /// Whether repeating this kind back-to-back on one surface says anything
    /// the previous one did not.
    ///
    /// The kinds that describe a state a surface is now in collapse: a second
    /// identical one is noise. The kinds that count an occurrence do not --
    /// `Looped` counts wraps, `SeekCompleted` counts landings, `SourceReplaced`
    /// counts teardowns, and each `Error` carries its own failure.
    ///
    /// `Ended` collapses because the transport reaching its end and staying
    /// there is one fact rather than one per frame.
    fn collapses_when_repeated(self) -> bool {
        matches!(
            self,
            Self::SourceLoading
                | Self::Ready
                | Self::Started
                | Self::Paused
                | Self::Stopped
                | Self::Ended
                | Self::Stalled
        )
    }
}

/// A lifecycle event of one video surface.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct VideoEvent {
    pub kind: VideoEventKind,
    /// The entity that holds the surface: the canvas its `<video>` element is
    /// on.
    pub owner: Entity,
    /// Which surface the event belongs to. It decides whether two events
    /// describe the same playback.
    pub surface: VideoSurface,
    /// Whether [`Self::surface`] survives an edit to the document. False means
    /// the element carries no authored id, so the handle is worth comparing
    /// within a frame and never worth storing.
    pub surface_is_stable: bool,
    /// Which of the surface's sources this is about, counting from one.
    ///
    /// Without it an event drained a frame late cannot be told from one about
    /// the clip that replaced it. Stamped by
    /// [`crate::engine::video_raise`] from the surface's own count, so
    /// there is only ever one copy of the number.
    pub generation: u32,
    /// Why playback failed, when [`Self::kind`] is [`VideoEventKind::Error`].
    /// `None` for every other kind.
    pub error: Option<VideoPlaybackError>,
}

impl acacia_ecs::Event for VideoEvent {}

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
    pub fn drain_front(&mut self, count: usize) -> std::collections::vec_deque::Drain<'_, VideoEvent> {
        let count = count.min(self.events.len());
        self.events.drain(0..count)
    }

    /// Remove and return every queued event in emission order.
    pub fn drain_all(&mut self) -> std::collections::vec_deque::Drain<'_, VideoEvent> {
        self.events.drain(..)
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
        // Same kind about a different source is not a repeat: the first is the
        // last word on a clip that has been replaced, and collapsing it would
        // leave the queue describing the new source with the old one's event.
        self.events
            .iter()
            .rev()
            .find(|queued| queued.surface == event.surface)
            .is_some_and(|latest| latest.kind == event.kind && latest.generation == event.generation)
    }

    fn evict_one(&mut self) {
        let index = self
            .events
            .iter()
            .position(|event| event.kind != VideoEventKind::Error)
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

/// Engine event identifier and phase for a [`VideoEventKind`].
pub const fn video_event_spec(kind: VideoEventKind) -> (EventId, EventPhase) {
    match kind {
        VideoEventKind::SourceLoading => (EventId::VIDEO_SOURCE_LOADING, EventPhase::Start),
        VideoEventKind::SourceReplaced => (EventId::VIDEO_SOURCE_REPLACED, EventPhase::End),
        VideoEventKind::Ready => (EventId::VIDEO_READY, EventPhase::Start),
        VideoEventKind::Started => (EventId::VIDEO_STARTED, EventPhase::Start),
        VideoEventKind::Paused => (EventId::VIDEO_PAUSED, EventPhase::Start),
        VideoEventKind::Stopped => (EventId::VIDEO_STOPPED, EventPhase::End),
        VideoEventKind::SeekCompleted => (EventId::VIDEO_SEEK_COMPLETED, EventPhase::End),
        VideoEventKind::Ended => (EventId::VIDEO_ENDED, EventPhase::End),
        VideoEventKind::Looped => (EventId::VIDEO_LOOPED, EventPhase::End),
        VideoEventKind::Stalled => (EventId::VIDEO_STALLED, EventPhase::Update),
        VideoEventKind::Error => (EventId::VIDEO_ERROR, EventPhase::Cancel),
    }
}

/// Publish one [`VideoEvent`] onto the unified [`EngineEventQueue`].
pub fn publish_video_event_to_queue(queue: &mut EngineEventQueue, event: &VideoEvent) {
    let (event_id, phase) = video_event_spec(event.kind);
    let (u32_1, u32_2, u32_3, message) = match &event.error {
        Some(error) => (
            u32::from(error.category().code_internal()),
            u32::from(error.backend_internal().map_or(0, |backend| backend.code())),
            u32::from(error.is_retryable()),
            Some(error.message()),
        ),
        None => (0, 0, 0, None),
    };
    let draft = EventDraft {
        source_entity: event.owner,
        source_id: event.surface.value(),
        flags: u32::from(event.surface_is_stable),
        u32_0: event.generation,
        u32_1,
        u32_2,
        u32_3,
        ..EventDraft::new(event_id, phase)
    };
    match message.filter(|m| !m.is_empty()) {
        Some(msg) => queue.push_with_arena(draft, |arena| arena.write_str(msg)),
        None => queue.push(draft),
    };
}

/// Drain staged events from [`crate::instance::VideoState`] into ECS
/// `Events<VideoEvent>` and [`EngineEventQueue`].
pub fn flush_video_events(world: &mut acacia_ecs::World) {
    let Some(mut state) = world.remove_resource::<crate::instance::VideoState>() else {
        return;
    };
    let drained: Vec<VideoEvent> = if state.events.is_empty() {
        Vec::new()
    } else {
        state.events.drain_all().collect()
    };
    world.insert_resource(state);
    if drained.is_empty() {
        return;
    }
    world.register_event::<VideoEvent>();
    let mut queue = world.remove_resource::<EngineEventQueue>();
    for event in drained {
        if let Some(ref mut queue) = queue {
            publish_video_event_to_queue(queue, &event);
        }
        world.send_event(event);
    }
    if let Some(queue) = queue {
        world.insert_resource(queue);
    }
}

pub(crate) fn flush_video_events_early_system(
    mut state: acacia_ecs::ResMut<crate::instance::VideoState>,
    mut events: acacia_ecs::EventWriter<VideoEvent>,
    mut queue: Option<acacia_ecs::ResMut<EngineEventQueue>>,
) {
    if state.events.is_empty() {
        return;
    }
    for event in state.events.drain_all() {
        if let Some(queue) = queue.as_deref_mut() {
            publish_video_event_to_queue(queue, &event);
        }
        events.send_current(event);
    }
}

#[cfg(feature = "ui")]
pub(crate) fn flush_video_events_if_queue_present(world: &mut acacia_ecs::World) {
    if world.get_resource::<EngineEventQueue>().is_some() {
        flush_video_events(world);
    }
}

#[cfg(test)]
#[path = "tests/events/mod.rs"]
mod tests;

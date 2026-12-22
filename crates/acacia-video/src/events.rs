//! Playback lifecycle events.
//!
//! Events raised on [`crate::instance::VideoState`] are flushed into ECS
//! `Events<VideoEvent>` and the unified [`acacia_events::EngineEventQueue`].

use std::collections::VecDeque;

use acacia_core::Entity;
use acacia_events::{EngineEventQueue, EventDraft, EventId, EventPhase};

use crate::error::VideoPlaybackError;
use crate::instance::{VideoSurfaceId, VideoSurfaceToken};

/// Version of the script-visible video event discriminant table.
pub const VIDEO_EVENT_DISCRIMINANTS_VERSION: u32 = 0;

/// What happened to a playing video.
///
/// Declared in lifecycle order. The ABI order is [`Self::code`]'s, which is the
/// order the codes were assigned in -- the two differ because renumbering a
/// code that has already crossed the boundary is not worth a tidier list.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum VideoEventKind {
    /// A source began loading on this surface. Its generation is the event's.
    SourceLoading,
    /// The clip this surface was showing was torn down, because the source
    /// changed or was cleared. The generation is the one that ended.
    ///
    /// A source that failed to load never reaches this: nothing was showing,
    /// and the failure already said so.
    SourceReplaced,
    /// A frame is presentable where none was -- the first of a source, the
    /// first after a seek, or the first after a stall.
    Ready,
    /// The transport began playing, from stopped or from paused.
    Started,
    /// The transport is holding the frame it was showing.
    Paused,
    /// The transport stopped and the position reset to zero. Accompanies
    /// [`Self::Ended`], which says why that particular stop happened.
    Stopped,
    /// The frame at a seek target is presentable. Only a seek a caller asked
    /// for raises this; a clip restarting from its end repositions too, and a
    /// game that did not ask has no completion to hear about.
    SeekCompleted,
    /// A non-looping clip reached its end and stopped.
    Ended,
    /// A looping clip wrapped back to the start.
    Looped,
    /// The transport is playing and there is no frame to show. Raised only once
    /// a source has shown something: before that the surface is loading, which
    /// [`Self::SourceLoading`] already said.
    Stalled,
    /// Playback failed. Carries a category a game can branch on, the text,
    /// and the backend that produced it when one did.
    Error(VideoPlaybackError),
}

impl VideoEventKind {
    /// The value this kind travels as across the ABI.
    ///
    /// Written out rather than derived from the discriminant, for the reason
    /// `VideoPlaybackState`'s ABI code is: the list is declared in lifecycle order and
    /// the codes were assigned in the order the kinds were added, so deriving
    /// them would renumber every event the day a kind is inserted.
    pub(crate) fn code_internal(&self) -> u8 {
        match self {
            Self::Started => 0,
            Self::Ended => 1,
            Self::Looped => 2,
            Self::Error(_) => 3,
            Self::SourceLoading => 4,
            Self::SourceReplaced => 5,
            Self::Ready => 6,
            Self::Paused => 7,
            Self::Stopped => 8,
            Self::SeekCompleted => 9,
            Self::Stalled => 10,
        }
    }

    fn is_error(&self) -> bool {
        matches!(self, Self::Error(_))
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
    fn collapses_when_repeated(&self) -> bool {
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

/// A lifecycle event addressed to the UI `<Video>` node that produced it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoEvent {
    /// Which surface the event belongs to.
    ///
    /// This is the identity, and it is what decides whether two events
    /// describe the same playback.
    pub surface: VideoSurfaceId,
    /// Which of the surface's sources this is about, counting from one.
    ///
    /// Without it an event drained a frame late cannot be told from one about
    /// the clip that replaced it. Stamped by
    /// [`crate::instance::VideoState::raise`] from the surface's own count, so
    /// there is only ever one copy of the number.
    pub generation: u32,
    pub kind: VideoEventKind,
}

impl acacia_ecs::Event for VideoEvent {}

impl VideoEvent {
    /// The canvas the event's surface lives on.
    pub fn entity(&self) -> Entity {
        self.surface.entity()
    }

    /// The name the surface answers to outside the engine.
    pub fn token(&self) -> VideoSurfaceToken {
        self.surface.token()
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
            .find(|queued| queued.same_surface(event))
            .is_some_and(|latest| latest.kind == event.kind && latest.generation == event.generation)
    }

    fn evict_one(&mut self) {
        let index = self.events.iter().position(|event| !event.kind.is_error()).unwrap_or(0);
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
pub const fn video_event_spec(kind: &VideoEventKind) -> (EventId, EventPhase) {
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
        VideoEventKind::Error(_) => (EventId::VIDEO_ERROR, EventPhase::Cancel),
    }
}

/// Publish one [`VideoEvent`] onto the unified [`EngineEventQueue`].
pub fn publish_video_event_to_queue(queue: &mut EngineEventQueue, event: &VideoEvent) {
    let (event_id, phase) = video_event_spec(&event.kind);
    let (u32_1, u32_2, u32_3, message) = match &event.kind {
        VideoEventKind::Error(error) => (
            u32::from(error.category().code_internal()),
            u32::from(error.backend_internal().map_or(0, |backend| backend.code())),
            u32::from(error.is_retryable()),
            Some(error.message()),
        ),
        _ => (0, 0, 0, None),
    };
    let draft = EventDraft {
        source_entity: event.entity(),
        source_id: event.token().value(),
        flags: u32::from(event.surface.is_stable()),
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

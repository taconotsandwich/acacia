use super::*;
use crate::error::PlaybackError;

fn event(dom_index: u32, kind: VideoEventKind) -> VideoEvent {
    surface_event(
        VideoSurfaceId::positional(Entity::new(1, 0), dom_index),
        kind,
    )
}

fn surface_event(surface: VideoSurfaceId, kind: VideoEventKind) -> VideoEvent {
    VideoEvent {
        surface,
        generation: 1,
        kind,
    }
}

fn kinds(queue: &VideoEventQueue) -> Vec<VideoEventKind> {
    queue.iter().map(|event| event.kind.clone()).collect()
}

#[test]
fn v1_event_discriminants_are_exact() {
    assert_eq!(VIDEO_EVENT_DISCRIMINANTS_V1, 1);
    for (kind, expected) in [
        (VideoEventKind::Started, 0),
        (VideoEventKind::Ended, 1),
        (VideoEventKind::Looped, 2),
        (VideoEventKind::Error(PlaybackError::source("error")), 3),
        (VideoEventKind::SourceLoading, 4),
        (VideoEventKind::SourceReplaced, 5),
        (VideoEventKind::Ready, 6),
        (VideoEventKind::Paused, 7),
        (VideoEventKind::Stopped, 8),
        (VideoEventKind::SeekCompleted, 9),
        (VideoEventKind::Stalled, 10),
    ] {
        assert_eq!(kind.code(), expected, "{kind:?} changed its v1 value");
    }
}

#[test]
fn queue_stays_bounded_and_counts_what_it_dropped() {
    let mut queue = VideoEventQueue::with_capacity(4);
    for _ in 0..64 {
        queue.push(event(0, VideoEventKind::Looped));
    }
    assert_eq!(queue.len(), 4, "never exceeds capacity");
    assert_eq!(queue.dropped(), 60, "overflow is observable");
}

#[test]
fn repeated_transport_states_collapse_per_surface() {
    let mut queue = VideoEventQueue::new();
    queue.push(event(0, VideoEventKind::Started));
    queue.push(event(0, VideoEventKind::Started));
    queue.push(event(1, VideoEventKind::Started));
    queue.push(event(0, VideoEventKind::Started));
    assert_eq!(
        kinds(&queue),
        vec![VideoEventKind::Started, VideoEventKind::Started],
        "one per surface; the third collapses against surface 0's latest"
    );
    assert_eq!(queue.dropped(), 0, "collapsing is not a drop");
}

/// Collapsing is what keeps a surface stuck on one state from filling the
/// queue. It must not reach across a source change: the two events are about
/// different clips, and the queue would end up describing the new one with the
/// old one's report.
#[test]
fn a_repeat_about_a_different_source_is_not_a_repeat() {
    let surface = VideoSurfaceId::positional(Entity::new(1, 0), 0);
    let mut queue = VideoEventQueue::new();
    queue.push(VideoEvent {
        surface: surface.clone(),
        generation: 1,
        kind: VideoEventKind::SourceLoading,
    });
    queue.push(VideoEvent {
        surface,
        generation: 2,
        kind: VideoEventKind::SourceLoading,
    });
    assert_eq!(queue.len(), 2);
}

#[test]
fn loops_and_errors_never_collapse() {
    let mut queue = VideoEventQueue::new();
    queue.push(event(0, VideoEventKind::Looped));
    queue.push(event(0, VideoEventKind::Looped));
    queue.push(event(
        0,
        VideoEventKind::Error(PlaybackError::source("boom")),
    ));
    queue.push(event(
        0,
        VideoEventKind::Error(PlaybackError::source("boom")),
    ));
    assert_eq!(
        queue.len(),
        4,
        "wrap counts and error text are not redundant"
    );
}

#[test]
fn a_transport_state_returns_after_an_intervening_change() {
    let mut queue = VideoEventQueue::new();
    queue.push(event(0, VideoEventKind::Started));
    queue.push(event(0, VideoEventKind::Ended));
    queue.push(event(0, VideoEventKind::Started));
    assert_eq!(
        kinds(&queue),
        vec![
            VideoEventKind::Started,
            VideoEventKind::Ended,
            VideoEventKind::Started
        ],
        "a replay is a real event, not a repeat"
    );
}

#[test]
fn routine_events_never_evict_a_terminal_error() {
    let mut queue = VideoEventQueue::with_capacity(3);
    queue.push(event(
        0,
        VideoEventKind::Error(PlaybackError::source("decode failed")),
    ));
    for index in 0..32 {
        queue.push(event(index % 2, VideoEventKind::Looped));
    }
    assert_eq!(queue.len(), 3);
    assert!(
        queue
            .iter()
            .any(|queued| queued.kind
                == VideoEventKind::Error(PlaybackError::source("decode failed"))),
        "the error outlives a burst of transport events"
    );
}

#[test]
fn an_all_error_queue_still_admits_the_newest_error() {
    let mut queue = VideoEventQueue::with_capacity(2);
    queue.push(event(
        0,
        VideoEventKind::Error(PlaybackError::source("first")),
    ));
    queue.push(event(
        0,
        VideoEventKind::Error(PlaybackError::source("second")),
    ));
    queue.push(event(
        0,
        VideoEventKind::Error(PlaybackError::source("third")),
    ));
    assert_eq!(
        kinds(&queue),
        vec![
            VideoEventKind::Error(PlaybackError::source("second")),
            VideoEventKind::Error(PlaybackError::source("third"))
        ],
        "the oldest error yields so the latest is always observable"
    );
    assert_eq!(queue.dropped(), 1);
}

#[test]
fn zero_capacity_still_holds_the_latest_event() {
    let mut queue = VideoEventQueue::with_capacity(0);
    queue.push(event(0, VideoEventKind::Started));
    queue.push(event(
        0,
        VideoEventKind::Error(PlaybackError::source("late")),
    ));
    assert_eq!(queue.capacity(), 1);
    assert_eq!(
        kinds(&queue),
        vec![VideoEventKind::Error(PlaybackError::source("late"))]
    );
}

#[test]
fn drain_front_takes_the_oldest_and_clamps_to_length() {
    let mut queue = VideoEventQueue::new();
    queue.push(event(0, VideoEventKind::Started));
    queue.push(event(0, VideoEventKind::Looped));
    queue.push(event(0, VideoEventKind::Ended));

    let taken: Vec<_> = queue.drain_front(2).map(|event| event.kind).collect();
    assert_eq!(taken, vec![VideoEventKind::Started, VideoEventKind::Looped]);
    assert_eq!(kinds(&queue), vec![VideoEventKind::Ended]);

    let rest: Vec<_> = queue.drain_front(99).map(|event| event.kind).collect();
    assert_eq!(rest, vec![VideoEventKind::Ended], "over-large counts clamp");
    assert!(queue.is_empty());
}

#[test]
fn an_authored_surface_collapses_across_a_reorder() {
    // The element may move anywhere in its document between these two events:
    // an authored surface is the same surface throughout, so the second
    // `Started` says nothing the first did not. Keyed on where the element sat
    // -- which is what the queue used to do -- this pair does not collapse.
    let surface = VideoSurfaceId::authored(Entity::new(1, 0), "intro");
    let mut queue = VideoEventQueue::new();
    queue.push(surface_event(surface.clone(), VideoEventKind::Started));
    queue.push(surface_event(surface, VideoEventKind::Started));
    assert_eq!(
        kinds(&queue),
        vec![VideoEventKind::Started],
        "one surface, so the repeat collapses wherever the element sits"
    );
}

#[test]
fn surfaces_sharing_a_dom_index_do_not_collapse_into_each_other() {
    // Two canvases, each with a `<video>` at index 0. Two playbacks, and the
    // second event must survive.
    let mut queue = VideoEventQueue::new();
    for canvas in [1, 2] {
        let surface = VideoSurfaceId::positional(Entity::new(canvas, 0), 0);
        queue.push(surface_event(surface, VideoEventKind::Started));
    }
    assert_eq!(
        kinds(&queue),
        vec![VideoEventKind::Started, VideoEventKind::Started],
        "distinct surfaces never collapse, whatever index they share"
    );
}

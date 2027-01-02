use acacia_core::engine::EntityBits;
use std::collections::HashSet;

use crate::loop_mode::LoopMode;
use crate::tags::{ActiveTagTracker, AnimationTag, AnimationTagSample, TagEventType, TagPayload};

fn make_tag(name: &str, start: f32, end: f32) -> AnimationTag {
    AnimationTag {
        name: name.to_string(),
        start_time: start,
        end_time: end,
        payload: TagPayload::None,
    }
}

type Events = Vec<(String, TagEventType, TagPayload)>;

/// One update of a clip of `duration`, moving between raw cursors.
fn update_clip(
    tracker: &mut ActiveTagTracker,
    tags: &[AnimationTag],
    previous_cursor: f32,
    cursor: f32,
    duration: f32,
    loop_mode: LoopMode,
) -> Events {
    tracker.update_many([AnimationTagSample {
        tags,
        previous_cursor,
        cursor,
        duration,
        loop_mode,
        lands: true,
    }])
}

fn update(tracker: &mut ActiveTagTracker, tags: &[AnimationTag], previous_cursor: f32, cursor: f32) -> Events {
    update_clip(tracker, tags, previous_cursor, cursor, 4.0, LoopMode::Once)
}

/// Whether an update moved over a point at `point`, by the events it fired.
fn crosses(point: f32, previous: f32, cursor: f32, duration: f32, mode: LoopMode) -> bool {
    let tags = vec![make_tag("hit", point, point)];
    let events = update_clip(&mut ActiveTagTracker::new(), &tags, previous, cursor, duration, mode);
    match events.len() {
        0 => false,
        2 => {
            assert_eq!(events[0].1, TagEventType::Enter);
            assert_eq!(events[1].1, TagEventType::Exit);
            true
        }
        count => panic!("a point fires once per update, fired {count} events"),
    }
}

#[test]
fn test_tag_enter_exit() {
    let tags = vec![make_tag("footstep", 0.5, 1.0)];
    let mut tracker = ActiveTagTracker::new();

    // Before the tag range — no events.
    let events = update(&mut tracker, &tags, 0.0, 0.3);
    assert!(events.is_empty());

    // Enter the tag range.
    let events = update(&mut tracker, &tags, 0.3, 0.6);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].0, "footstep");
    assert_eq!(events[0].1, TagEventType::Enter);

    // Still inside — no new events.
    let events = update(&mut tracker, &tags, 0.6, 0.8);
    assert!(events.is_empty());

    // Exit the tag range (time >= end_time).
    let events = update(&mut tracker, &tags, 0.8, 1.0);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].0, "footstep");
    assert_eq!(events[0].1, TagEventType::Exit);
}

#[test]
fn test_point_event() {
    let tags = vec![make_tag("hit", 0.5, 0.5)];
    let mut tracker = ActiveTagTracker::new();

    // Cross the point event — should emit enter + exit.
    let events = update(&mut tracker, &tags, 0.4, 0.6);
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].0, "hit");
    assert_eq!(events[0].1, TagEventType::Enter);
    assert_eq!(events[1].0, "hit");
    assert_eq!(events[1].1, TagEventType::Exit);

    // Same time range again — should NOT fire again.
    let events = update(&mut tracker, &tags, 0.6, 0.7);
    assert!(events.is_empty());
}

#[test]
fn test_force_exit_all() {
    let tags = vec![make_tag("run", 0.0, 2.0), make_tag("dust", 0.0, 1.5)];
    let mut tracker = ActiveTagTracker::new();

    // Enter both tags.
    let events = update(&mut tracker, &tags, 0.0, 0.5);
    assert_eq!(events.len(), 2);

    // Force exit all.
    let exits = tracker.force_exit_all();
    assert_eq!(exits.len(), 2);
    let names: HashSet<&str> = exits.iter().map(|(n, _)| n.as_str()).collect();
    assert!(names.contains("run"));
    assert!(names.contains("dust"));

    // Tracker should now be empty.
    assert!(!tracker.is_active("run"));
    assert!(!tracker.is_active("dust"));
}

#[test]
fn test_is_active() {
    let tags = vec![make_tag("attack", 1.0, 2.0)];
    let mut tracker = ActiveTagTracker::new();

    assert!(!tracker.is_active("attack"));

    update(&mut tracker, &tags, 0.5, 1.5);
    assert!(tracker.is_active("attack"));

    update(&mut tracker, &tags, 1.5, 2.5);
    assert!(!tracker.is_active("attack"));
}

#[test]
fn test_no_duplicate_events() {
    let tags = vec![make_tag("glow", 0.0, 1.0)];
    let mut tracker = ActiveTagTracker::new();

    // First update enters the tag.
    let events = update(&mut tracker, &tags, 0.0, 0.5);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].1, TagEventType::Enter);

    // Second update at same time — no events.
    let events = update(&mut tracker, &tags, 0.5, 0.5);
    assert!(events.is_empty());

    // Third update still inside — no events.
    let events = update(&mut tracker, &tags, 0.5, 0.7);
    assert!(events.is_empty());
}

#[test]
fn test_point_event_loop_boundary() {
    // A wrap is a distance on raw cursors, and every point on it is crossed.
    assert!(crosses(0.1, 0.9, 1.2, 1.0, LoopMode::Loop));
    assert!(crosses(0.95, 0.9, 1.2, 1.0, LoopMode::Loop));
    assert!(!crosses(0.5, 0.9, 1.2, 1.0, LoopMode::Loop));
}

#[test]
fn a_point_fires_once_per_update_over_several_loops() {
    assert!(crosses(0.1, 0.5, 3.5, 1.0, LoopMode::Loop));
}

#[test]
fn reverse_playback_crosses_points() {
    assert!(crosses(0.5, 0.6, 0.4, 4.0, LoopMode::Once));
    assert!(!crosses(0.5, 0.4, 0.3, 4.0, LoopMode::Once));
    // Going back over zero wraps to the clip's end.
    assert!(crosses(0.9, 0.1, -0.2, 1.0, LoopMode::Loop));
    assert!(!crosses(0.5, 0.1, -0.2, 1.0, LoopMode::Loop));
}

#[test]
fn reverse_playback_counts_where_it_lands_and_not_where_it_starts() {
    for mode in [LoopMode::Once, LoopMode::Loop] {
        assert!(crosses(0.25, 0.5, 0.25, 1.0, mode));
        assert!(!crosses(0.5, 0.5, 0.25, 1.0, mode));
    }
}

#[test]
fn a_ping_pong_clip_crosses_points_both_ways() {
    assert!(crosses(0.5, 0.4, 0.6, 1.0, LoopMode::PingPong));
    // The second half of the cycle plays the clip back.
    assert!(crosses(0.5, 1.4, 1.6, 1.0, LoopMode::PingPong));
    assert!(!crosses(0.5, 1.0, 1.2, 1.0, LoopMode::PingPong));
    // Over several cycles it is still once.
    assert!(crosses(0.5, 0.0, 7.0, 1.0, LoopMode::PingPong));
}

#[test]
fn a_clip_that_has_ended_stays_silent() {
    assert!(crosses(1.0, 0.9, 1.0, 1.0, LoopMode::Once));
    assert!(!crosses(1.0, 1.0, 1.1, 1.0, LoopMode::Once));
    assert!(!crosses(0.5, 1.1, 1.2, 1.0, LoopMode::Once));
}

#[test]
fn a_cursor_that_does_not_move_crosses_nothing() {
    assert!(!crosses(0.5, 0.5, 0.5, 1.0, LoopMode::Once));
    assert!(!crosses(0.5, 0.5, 0.5, 1.0, LoopMode::Loop));
}

#[test]
fn only_the_start_of_a_clip_counts_where_an_update_begins() {
    assert!(crosses(0.0, 0.0, 0.1, 1.0, LoopMode::Once));
    assert!(crosses(0.0, 0.0, 0.1, 1.0, LoopMode::Loop));
    assert!(!crosses(0.25, 0.25, 0.5, 1.0, LoopMode::Once));
    assert!(!crosses(0.25, 0.25, 0.5, 1.0, LoopMode::Loop));
    // A loop comes back around to its start.
    assert!(crosses(0.0, 0.9, 1.1, 1.0, LoopMode::Loop));
}

#[test]
fn a_point_outside_the_clip_never_fires() {
    assert!(!crosses(1.5, 0.9, 1.7, 1.0, LoopMode::Loop));
    assert!(!crosses(-0.5, 0.9, 1.7, 1.0, LoopMode::Loop));
}

#[test]
fn a_range_active_across_a_wrap_does_not_fire_again() {
    let tags = vec![make_tag("glow", 0.0, 0.5)];
    let mut tracker = ActiveTagTracker::new();
    let events = update_clip(&mut tracker, &tags, 0.0, 0.25, 1.0, LoopMode::Loop);
    assert_eq!(events.len(), 1);
    assert!(update_clip(&mut tracker, &tags, 0.25, 1.25, 1.0, LoopMode::Loop).is_empty());
    assert!(tracker.is_active("glow"));
}

#[test]
fn a_range_skipped_within_an_update_fires_nothing() {
    let tags = vec![make_tag("glow", 1.0, 2.0)];
    let mut tracker = ActiveTagTracker::new();
    assert!(update(&mut tracker, &tags, 0.5, 2.5).is_empty());
}

#[test]
fn push_animation_tag_engine_event_encodes_sorted_payload_entries() {
    let mut queue = acacia_events::EngineEventQueue::new();
    let entity = acacia_core::Entity::new(7, 1);
    let payload = TagPayload::Map(std::collections::HashMap::from([
        ("z_str".into(), acacia_value::Value::String("impact".into())),
        ("a_int".into(), acacia_value::Value::Int(42)),
    ]));
    crate::engine::push_animation_tag_engine_event(&mut queue, entity, "hit", TagEventType::Enter, &payload);
    crate::engine::push_animation_tag_engine_event(&mut queue, entity, "hit", TagEventType::Exit, &TagPayload::None);

    let mut records = [acacia_events::FfiEngineEvent::default(); 4];
    let mut arena = vec![0u8; 512];
    let query = acacia_events::EventDrainQuery {
        domain_mask: u32::MAX,
        ..acacia_events::EventDrainQuery::default()
    };
    let info = queue.read_batch(query, &mut records, &mut arena);
    assert_eq!(info.read_count, 2);
    assert_eq!(records[0].event_id, acacia_events::EventId::ANIMATION_TAG.0);
    assert_eq!(records[0].phase, acacia_events::EventPhase::Start as u8);
    assert_eq!(records[1].phase, acacia_events::EventPhase::End as u8);

    let mut reader = acacia_events::ArenaReader::new(
        &arena[records[0].payload_offset as usize..(records[0].payload_offset + records[0].payload_len) as usize],
    );
    assert_eq!(reader.read_str(), Some("hit"));
    assert_eq!(reader.read_u32(), Some(2));
    assert_eq!(reader.read_str(), Some("a_int"));
    assert_eq!(reader.read_u8(), Some(1));
    assert_eq!(reader.read_i32(), Some(42));
    assert_eq!(reader.read_str(), Some("z_str"));
    assert_eq!(reader.read_u8(), Some(3));
    assert_eq!(reader.read_str(), Some("impact"));
    assert_eq!(reader.remaining(), 0);
}

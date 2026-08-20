use super::*;
use std::collections::HashSet;

fn make_tag(name: &str, start: f32, end: f32) -> AnimationTag {
    AnimationTag {
        name: name.to_string(),
        start_time: start,
        end_time: end,
        payload: TagPayload::None,
    }
}

#[test]
fn test_tag_enter_exit() {
    let tags = vec![make_tag("footstep", 0.5, 1.0)];
    let mut tracker = ActiveTagTracker::new();

    // Before the tag range — no events.
    let events = tracker.update(&tags, 0.3, 0.0);
    assert!(events.is_empty());

    // Enter the tag range.
    let events = tracker.update(&tags, 0.6, 0.3);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].0, "footstep");
    assert_eq!(events[0].1, TagEventType::Enter);

    // Still inside — no new events.
    let events = tracker.update(&tags, 0.8, 0.6);
    assert!(events.is_empty());

    // Exit the tag range (time >= end_time).
    let events = tracker.update(&tags, 1.0, 0.8);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].0, "footstep");
    assert_eq!(events[0].1, TagEventType::Exit);
}

#[test]
fn test_point_event() {
    let tags = vec![make_tag("hit", 0.5, 0.5)];
    let mut tracker = ActiveTagTracker::new();

    // Cross the point event — should emit enter + exit.
    let events = tracker.update(&tags, 0.6, 0.4);
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].0, "hit");
    assert_eq!(events[0].1, TagEventType::Enter);
    assert_eq!(events[1].0, "hit");
    assert_eq!(events[1].1, TagEventType::Exit);

    // Same time range again — should NOT fire again.
    let events = tracker.update(&tags, 0.7, 0.6);
    assert!(events.is_empty());
}

#[test]
fn test_force_exit_all() {
    let tags = vec![make_tag("run", 0.0, 2.0), make_tag("dust", 0.0, 1.5)];
    let mut tracker = ActiveTagTracker::new();

    // Enter both tags.
    let events = tracker.update(&tags, 0.5, 0.0);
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

    tracker.update(&tags, 1.5, 0.5);
    assert!(tracker.is_active("attack"));

    tracker.update(&tags, 2.5, 1.5);
    assert!(!tracker.is_active("attack"));
}

#[test]
fn test_no_duplicate_events() {
    let tags = vec![make_tag("glow", 0.0, 1.0)];
    let mut tracker = ActiveTagTracker::new();

    // First update enters the tag.
    let events = tracker.update(&tags, 0.5, 0.0);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].1, TagEventType::Enter);

    // Second update at same time — no events.
    let events = tracker.update(&tags, 0.5, 0.5);
    assert!(events.is_empty());

    // Third update still inside — no events.
    let events = tracker.update(&tags, 0.7, 0.5);
    assert!(events.is_empty());
}

#[test]
fn test_point_event_loop_boundary() {
    // Point event at t=0.1 in a clip that loops at t=1.0.
    let tags = vec![make_tag("hit", 0.1, 0.1)];
    let mut tracker = ActiveTagTracker::new();

    // Normal forward crossing works.
    let events = tracker.update(&tags, 0.2, 0.0);
    assert_eq!(events.len(), 2, "should fire enter+exit on normal cross");

    // Simulate loop wraparound: prev_time=0.9, time=0.2 (looped).
    // The point at 0.1 is in the [0..0.2] segment after the wrap.
    let events = tracker.update(&tags, 0.2, 0.9);
    assert_eq!(
        events.len(),
        2,
        "should fire enter+exit on loop boundary cross"
    );
    assert_eq!(events[0].1, TagEventType::Enter);
    assert_eq!(events[1].1, TagEventType::Exit);
}

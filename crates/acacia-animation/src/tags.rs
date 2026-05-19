// Batch 3: Animation tags

use serde::{Deserialize, Serialize};

use acacia_core::{AssetId, Entity};
use glam::Vec3;
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum TagPayloadValue {
    Float(f32),
    Int(i32),
    Bool(bool),
    String(String),
    Vec3(Vec3),
    AssetRef(AssetId),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum TagPayload {
    None,
    Map(HashMap<String, TagPayloadValue>),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimationTag {
    pub name: String,
    pub start_time: f32,
    pub end_time: f32,
    pub payload: TagPayload,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagEventType {
    Enter,
    Exit,
}

#[derive(Debug, Clone)]
pub struct AnimationTagEvent {
    pub entity: Entity,
    pub tag_name: String,
    pub event_type: TagEventType,
    pub payload: TagPayload,
}

impl acacia_ecs::Event for AnimationTagEvent {}

/// Tracks which tags are currently active for an entity. Used to detect
/// enter/exit events across animation updates.
#[derive(Debug, Clone, Default)]
pub struct ActiveTagTracker {
    active_tags: HashMap<String, TagPayload>,
}

#[derive(Debug, Clone, Copy)]
pub struct AnimationTagSample<'a> {
    pub tags: &'a [AnimationTag],
    pub time: f32,
    pub prev_time: f32,
}

impl ActiveTagTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Given the current clip time and previous clip time, detect which tags
    /// enter and exit. Returns a vec of (tag_name, event_type, payload) tuples.
    ///
    /// A tag is "active" when `start_time <= time && time < end_time`
    /// for range tags, or when the point is crossed for point events
    /// (start_time == end_time).
    ///
    /// On enter: if tag is active now but wasn't before, emit Enter.
    /// On exit: if tag was active before but isn't now, emit Exit.
    /// For point events: emit both Enter and Exit in the same frame.
    pub fn update(
        &mut self,
        tags: &[AnimationTag],
        time: f32,
        prev_time: f32,
    ) -> Vec<(String, TagEventType, TagPayload)> {
        self.update_many([AnimationTagSample {
            tags,
            time,
            prev_time,
        }])
    }

    pub fn update_many<'a, I>(&mut self, samples: I) -> Vec<(String, TagEventType, TagPayload)>
    where
        I: IntoIterator<Item = AnimationTagSample<'a>>,
    {
        let mut events = Vec::new();
        let mut now_active: HashMap<String, TagPayload> = HashMap::new();

        for sample in samples {
            for tag in sample.tags {
                let is_point_event = (tag.start_time - tag.end_time).abs() < f32::EPSILON;

                if is_point_event {
                    let crossed = if sample.prev_time <= sample.time {
                        sample.prev_time <= tag.start_time && tag.start_time <= sample.time
                    } else {
                        sample.prev_time <= tag.start_time || tag.start_time <= sample.time
                    };
                    if crossed {
                        events.push((tag.name.clone(), TagEventType::Enter, tag.payload.clone()));
                        events.push((tag.name.clone(), TagEventType::Exit, tag.payload.clone()));
                    }
                } else {
                    let active_now = tag.start_time <= sample.time && sample.time < tag.end_time;
                    if active_now {
                        now_active.insert(tag.name.clone(), tag.payload.clone());
                    }
                }
            }
        }

        for (name, payload) in &now_active {
            if !self.active_tags.contains_key(name) {
                events.push((name.clone(), TagEventType::Enter, payload.clone()));
            }
        }

        for (name, payload) in &self.active_tags {
            if !now_active.contains_key(name) {
                events.push((name.clone(), TagEventType::Exit, payload.clone()));
            }
        }

        self.active_tags = now_active;
        events
    }

    /// Force-exit all currently active tags (on clip interruption).
    /// Returns exit events for each previously active tag.
    pub fn force_exit_all(&mut self) -> Vec<(String, TagPayload)> {
        let exits: Vec<(String, TagPayload)> = self.active_tags.drain().collect();
        exits
    }

    /// Check if a tag is currently active.
    pub fn is_active(&self, name: &str) -> bool {
        self.active_tags.contains_key(name)
    }
}

#[cfg(test)]
mod tests {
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
}

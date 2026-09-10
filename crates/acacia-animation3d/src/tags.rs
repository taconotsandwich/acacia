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
    Map(
        #[serde(serialize_with = "crate::state_codec::ordered_map")]
        HashMap<String, TagPayloadValue>,
    ),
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
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ActiveTagTracker {
    #[serde(serialize_with = "crate::state_codec::ordered_map")]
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

        let mut entering: Vec<_> = now_active.iter().collect();
        entering.sort_by(|(a, _), (b, _)| a.cmp(b));
        for (name, payload) in entering {
            if !self.active_tags.contains_key(name) {
                events.push((name.clone(), TagEventType::Enter, payload.clone()));
            }
        }

        let mut leaving: Vec<_> = self.active_tags.iter().collect();
        leaving.sort_by(|(a, _), (b, _)| a.cmp(b));
        for (name, payload) in leaving {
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
        let mut exits: Vec<(String, TagPayload)> = self.active_tags.drain().collect();
        exits.sort_by(|(a, _), (b, _)| a.cmp(b));
        exits
    }

    /// Check if a tag is currently active.
    pub fn is_active(&self, name: &str) -> bool {
        self.active_tags.contains_key(name)
    }
}

#[cfg(test)]
#[path = "tests/tags/mod.rs"]
mod tests;

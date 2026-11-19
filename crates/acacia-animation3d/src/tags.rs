// Batch 3: Animation tags

use serde::{Deserialize, Serialize};

use crate::clip::LoopMode;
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

/// One clip sampled this update. Cursors are raw: they count up past the clip's
/// duration and down past zero, so a wrap is a distance and not a jump back.
#[derive(Debug, Clone, Copy)]
pub struct AnimationTagSample<'a> {
    pub tags: &'a [AnimationTag],
    pub previous_cursor: f32,
    pub cursor: f32,
    pub duration: f32,
    pub loop_mode: LoopMode,
    /// False when this update left the clip: it still crosses points on the way
    /// out but lands on no range.
    pub lands: bool,
}

impl AnimationTagSample<'_> {
    /// Whether this update moved over `point`, a time on the clip, in either
    /// direction. Where it starts is not crossed, except a point at the very
    /// start of the clip; where it lands is.
    fn crossed(&self, point: f32) -> bool {
        let (previous, cursor, duration) = (self.previous_cursor, self.cursor, self.duration);
        if duration <= 0.0 || previous == cursor || !(0.0..=duration).contains(&point) {
            return false;
        }
        if previous == 0.0 && point == 0.0 && cursor > 0.0 {
            return true;
        }
        match self.loop_mode {
            LoopMode::Once => {
                let (from, to) = (previous.clamp(0.0, duration), cursor.clamp(0.0, duration));
                if to > from {
                    from < point && point <= to
                } else {
                    to <= point && point < from
                }
            }
            LoopMode::Loop => periodic(previous, cursor, duration, point),
            LoopMode::PingPong => {
                periodic(previous, cursor, 2.0 * duration, point)
                    || periodic(previous, cursor, 2.0 * duration, 2.0 * duration - point)
            }
        }
    }
}

/// Whether a move from `previous` to `cursor` passes `point` or one of its
/// repeats every `period`.
fn periodic(previous: f32, cursor: f32, period: f32, point: f32) -> bool {
    let (low, high) = (previous.min(cursor), previous.max(cursor));
    if cursor > previous {
        point + ((high - point) / period).floor() * period > low
    } else {
        point + ((low - point) / period).ceil() * period < high
    }
}

impl ActiveTagTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Given the clips sampled this update, detect which tags enter and exit.
    /// Returns a vec of (tag_name, event_type, payload) tuples.
    ///
    /// A tag is "active" when `start_time <= time && time < end_time`
    /// for range tags, where `time` is where the cursor lands on the clip, or
    /// when the point is crossed for point events (start_time == end_time).
    ///
    /// On enter: if tag is active now but wasn't before, emit Enter.
    /// On exit: if tag was active before but isn't now, emit Exit.
    /// For point events: emit both Enter and Exit in the same frame.
    ///
    /// Only where an update lands decides a range: one skipped within an update
    /// fires nothing, and one active across a wrap does not fire again. A point
    /// fires once per update however many loops it covers, and reverse playback
    /// crosses points too.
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
                    if sample.crossed(tag.start_time) {
                        events.push((tag.name.clone(), TagEventType::Enter, tag.payload.clone()));
                        events.push((tag.name.clone(), TagEventType::Exit, tag.payload.clone()));
                    }
                } else if sample.lands {
                    let time = sample.loop_mode.wrap(sample.cursor, sample.duration);
                    if tag.start_time <= time && time < tag.end_time {
                        now_active.insert(tag.name.clone(), tag.payload.clone());
                    }
                }
            }
        }

        let mut entering: Vec<_> = now_active.iter().collect();
        entering.sort_by_key(|(a, _)| *a);
        for (name, payload) in entering {
            if !self.active_tags.contains_key(name) {
                events.push((name.clone(), TagEventType::Enter, payload.clone()));
            }
        }

        let mut leaving: Vec<_> = self.active_tags.iter().collect();
        leaving.sort_by_key(|(a, _)| *a);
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

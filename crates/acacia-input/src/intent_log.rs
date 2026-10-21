use crate::hash::HashMap;
use serde::{Deserialize, Serialize};

use crate::control_path::ActionId;
use crate::types::{ActionPhase, ActionValue};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActionIntent {
    pub action_id: ActionId,
    pub phase: ActionPhase,
    pub value: ActionValue,
    pub timestamp: f64,
    pub frame: u64,
    pub consumed: u64,
}

impl Default for ActionIntent {
    fn default() -> Self {
        Self {
            action_id: ActionId(0),
            phase: ActionPhase::Waiting,
            value: ActionValue::default(),
            timestamp: 0.0,
            frame: 0,
            consumed: 0,
        }
    }
}

pub struct IntentRing {
    entries: Vec<ActionIntent>,
    head: usize,
    len: usize,
    capacity: usize,
}

impl IntentRing {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(1);
        Self {
            entries: vec![ActionIntent::default(); cap],
            head: 0,
            len: 0,
            capacity: cap,
        }
    }

    pub fn push(&mut self, intent: ActionIntent) {
        if self.len < self.capacity {
            let slot = (self.head + self.len) % self.capacity;
            self.entries[slot] = intent;
            self.len += 1;
        } else {
            self.entries[self.head] = intent;
            self.head = (self.head + 1) % self.capacity;
        }
    }

    pub fn get(&self, index: usize) -> Option<&ActionIntent> {
        if index >= self.len {
            return None;
        }
        let slot = (self.head + self.len - 1 - index) % self.capacity;
        Some(&self.entries[slot])
    }

    pub fn get_mut(&mut self, index: usize) -> Option<&mut ActionIntent> {
        if index >= self.len {
            return None;
        }
        let slot = (self.head + self.len - 1 - index) % self.capacity;
        Some(&mut self.entries[slot])
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn get_newest(&self) -> Option<&ActionIntent> {
        self.get(0)
    }

    pub fn iter(&self) -> impl Iterator<Item = &ActionIntent> {
        let capacity = self.capacity;
        let head = self.head;
        let len = self.len;
        (0..len).map(move |i| {
            let slot = (head + len - 1 - i) % capacity;
            &self.entries[slot]
        })
    }

    pub fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
    }
}

fn is_consumed(intent: &ActionIntent, consumer_bit: Option<u8>) -> bool {
    match consumer_bit {
        None => false,
        Some(bit) => {
            let mask = 1u64 << (bit as u64);
            intent.consumed & mask != 0
        }
    }
}

struct LiveActionValue {
    value: ActionValue,
    actuated: bool,
    frame: u64,
    consumed: u64,
}

pub struct IntentLog {
    live_values: HashMap<ActionId, LiveActionValue>,
    rings: HashMap<ActionId, IntentRing>,
    default_capacity: usize,
}

impl IntentLog {
    pub fn new(capacity: usize) -> Self {
        Self {
            live_values: HashMap::default(),
            rings: HashMap::default(),
            default_capacity: capacity,
        }
    }

    pub fn push(&mut self, intent: ActionIntent) {
        self.live_values.insert(
            intent.action_id,
            LiveActionValue {
                value: intent.value.clone(),
                actuated: matches!(intent.phase, ActionPhase::Started | ActionPhase::Performed),
                frame: intent.frame,
                consumed: intent.consumed,
            },
        );
        let cap = self.default_capacity;
        self.rings
            .entry(intent.action_id)
            .or_insert_with(|| IntentRing::new(cap))
            .push(intent);
    }

    pub fn was_pressed_this_frame(
        &self,
        action_id: ActionId,
        frame: u64,
        consumer_bit: Option<u8>,
    ) -> bool {
        let Some(ring) = self.rings.get(&action_id) else {
            return false;
        };
        ring.iter().any(|e| {
            e.frame == frame && e.phase == ActionPhase::Started && !is_consumed(e, consumer_bit)
        })
    }

    pub fn was_released_this_frame(
        &self,
        action_id: ActionId,
        frame: u64,
        consumer_bit: Option<u8>,
    ) -> bool {
        let Some(ring) = self.rings.get(&action_id) else {
            return false;
        };
        ring.iter().any(|e| {
            e.frame == frame && e.phase == ActionPhase::Canceled && !is_consumed(e, consumer_bit)
        })
    }

    pub fn was_performed_this_frame(
        &self,
        action_id: ActionId,
        frame: u64,
        consumer_bit: Option<u8>,
    ) -> bool {
        let Some(ring) = self.rings.get(&action_id) else {
            return false;
        };
        ring.iter().any(|e| {
            e.frame == frame && e.phase == ActionPhase::Performed && !is_consumed(e, consumer_bit)
        })
    }

    pub fn is_pressed(&self, action_id: ActionId, consumer_bit: Option<u8>) -> bool {
        self.live_values.get(&action_id).is_some_and(|state| {
            state.actuated && consumer_bit.is_none_or(|bit| state.consumed & (1u64 << bit) == 0)
        })
    }

    pub fn current_value(&self, action_id: ActionId, consumer_bit: Option<u8>) -> ActionValue {
        self.live_values
            .get(&action_id)
            .filter(|state| consumer_bit.is_none_or(|bit| state.consumed & (1u64 << bit) == 0))
            .map(|state| state.value.clone())
            .unwrap_or_default()
    }

    pub(crate) fn actuated_action_ids(&self) -> impl Iterator<Item = ActionId> + '_ {
        self.live_values
            .iter()
            .filter(|(_, value)| value.actuated)
            .map(|(id, _)| *id)
    }

    pub(crate) fn set_current_value(
        &mut self,
        action_id: ActionId,
        value: ActionValue,
        actuated: bool,
        frame: u64,
    ) {
        let consumed = self
            .live_values
            .get(&action_id)
            .filter(|state| state.frame == frame)
            .map_or(0, |state| state.consumed);
        self.live_values.insert(
            action_id,
            LiveActionValue {
                actuated,
                value,
                frame,
                consumed,
            },
        );
    }

    pub fn was_performed_within(
        &self,
        action_id: ActionId,
        timestamp: f64,
        window: f64,
        consumer_bit: Option<u8>,
    ) -> bool {
        let Some(ring) = self.rings.get(&action_id) else {
            return false;
        };
        let start = timestamp - window;
        ring.iter().any(|e| {
            e.phase == ActionPhase::Performed
                && e.timestamp >= start
                && e.timestamp <= timestamp
                && !is_consumed(e, consumer_bit)
        })
    }

    pub fn was_released_within(
        &self,
        action_id: ActionId,
        timestamp: f64,
        window: f64,
        consumer_bit: Option<u8>,
    ) -> bool {
        let Some(ring) = self.rings.get(&action_id) else {
            return false;
        };
        let start = timestamp - window;
        ring.iter().any(|e| {
            e.phase == ActionPhase::Canceled
                && e.timestamp >= start
                && e.timestamp <= timestamp
                && !is_consumed(e, consumer_bit)
        })
    }

    pub fn press_count(
        &self,
        action_id: ActionId,
        timestamp: f64,
        window: f64,
        consumer_bit: Option<u8>,
    ) -> u32 {
        let Some(ring) = self.rings.get(&action_id) else {
            return 0;
        };
        let start = timestamp - window;
        ring.iter()
            .filter(|e| {
                e.phase == ActionPhase::Started
                    && e.timestamp >= start
                    && e.timestamp <= timestamp
                    && !is_consumed(e, consumer_bit)
            })
            .count() as u32
    }

    pub fn phase_duration(&self, action_id: ActionId, timestamp: f64) -> f64 {
        let Some(ring) = self.rings.get(&action_id) else {
            return 0.0;
        };
        let Some(most_recent) = ring.get_newest() else {
            return 0.0;
        };
        let current_phase = most_recent.phase;
        let mut phase_start_timestamp = most_recent.timestamp;
        for entry in ring.iter().skip(1) {
            if entry.phase == current_phase {
                phase_start_timestamp = entry.timestamp;
            } else {
                break;
            }
        }
        (timestamp - phase_start_timestamp).max(0.0)
    }

    pub fn read_history(
        &self,
        action_id: ActionId,
        timestamp: f64,
        window: f64,
    ) -> Vec<ActionIntent> {
        let Some(ring) = self.rings.get(&action_id) else {
            return Vec::new();
        };
        let start = timestamp - window;
        let mut entries: Vec<ActionIntent> = ring
            .iter()
            .filter(|e| e.timestamp >= start && e.timestamp <= timestamp)
            .cloned()
            .collect();
        entries.reverse();
        entries
    }

    pub(crate) fn frame_intents(&self, action_id: ActionId, frame: u64) -> Vec<&ActionIntent> {
        let mut entries: Vec<_> = self
            .rings
            .get(&action_id)
            .into_iter()
            .flat_map(|ring| ring.iter())
            .filter(|intent| intent.frame == frame && !is_consumed(intent, None))
            .collect();
        entries.reverse();
        entries
    }

    pub fn consume(&mut self, action_id: ActionId, frame: u64, consumer_bit: u8) {
        if let Some(state) = self
            .live_values
            .get_mut(&action_id)
            .filter(|state| state.frame == frame)
        {
            state.consumed |= 1u64 << consumer_bit;
        }
        let Some(ring) = self.rings.get_mut(&action_id) else {
            return;
        };
        let mask = 1u64 << (consumer_bit as u64);
        let len = ring.len();
        for i in 0..len {
            if let Some(entry) = ring.get_mut(i) {
                if entry.frame == frame {
                    entry.consumed |= mask;
                }
            }
        }
    }

    /// Consumes all intents for each of the given action IDs on the given frame
    /// using the reserved `consume_all` consumer bit (bit 63). This is used to
    /// enforce `consume_all` contexts so that lower-priority contexts cannot
    /// observe the same intents.
    pub fn consume_all_for_context(&mut self, action_ids: &[ActionId], frame: u64) {
        for &action_id in action_ids {
            self.consume(action_id, frame, CONSUME_ALL_BIT);
        }
    }
}

/// Reserved consumer bit used by `consume_all` context enforcement.
/// Bit 63 is never assigned to a regular context (the pool asserts `bit < 64`
/// and regular context bits are 0..=62), so it is safe to use here.
pub const CONSUME_ALL_BIT: u8 = 63;

#[cfg(test)]
#[path = "tests/intent_log/mod.rs"]
mod tests;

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

pub struct IntentLog {
    rings: HashMap<ActionId, IntentRing>,
    default_capacity: usize,
}

impl IntentLog {
    pub fn new(capacity: usize) -> Self {
        Self {
            rings: HashMap::default(),
            default_capacity: capacity,
        }
    }

    pub fn push(&mut self, intent: ActionIntent) {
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
        let Some(ring) = self.rings.get(&action_id) else {
            return false;
        };
        let Some(entry) = ring.get_newest() else {
            return false;
        };
        let active = entry.phase == ActionPhase::Started || entry.phase == ActionPhase::Performed;
        active && !is_consumed(entry, consumer_bit)
    }

    pub fn current_value(&self, action_id: ActionId, consumer_bit: Option<u8>) -> ActionValue {
        let Some(ring) = self.rings.get(&action_id) else {
            return ActionValue::default();
        };
        let Some(entry) = ring.get_newest() else {
            return ActionValue::default();
        };
        if is_consumed(entry, consumer_bit) {
            return ActionValue::default();
        }
        entry.value.clone()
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
            e.phase == ActionPhase::Started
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

    pub fn consume(&mut self, action_id: ActionId, frame: u64, consumer_bit: u8) {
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
mod tests {
    use super::*;

    fn make_intent(action_id: u32, phase: ActionPhase, timestamp: f64, frame: u64) -> ActionIntent {
        ActionIntent {
            action_id: ActionId(action_id),
            phase,
            value: ActionValue::Bool(
                phase == ActionPhase::Started || phase == ActionPhase::Performed,
            ),
            timestamp,
            frame,
            consumed: 0,
        }
    }

    fn make_intent_value(
        action_id: u32,
        phase: ActionPhase,
        value: ActionValue,
        timestamp: f64,
        frame: u64,
    ) -> ActionIntent {
        ActionIntent {
            action_id: ActionId(action_id),
            phase,
            value,
            timestamp,
            frame,
            consumed: 0,
        }
    }

    mod ring_buffer {
        use super::*;

        #[test]
        fn push_and_get_single_entry() {
            let mut ring = IntentRing::new(8);
            let intent = make_intent(1, ActionPhase::Started, 0.1, 1);
            ring.push(intent);
            assert_eq!(ring.len(), 1);
            let got = ring.get(0).expect("entry at 0");
            assert_eq!(got.frame, 1);
            assert_eq!(got.phase, ActionPhase::Started);
        }

        #[test]
        fn get_returns_none_out_of_bounds() {
            let ring = IntentRing::new(4);
            assert!(ring.get(0).is_none());
        }

        #[test]
        fn index_zero_is_most_recent() {
            let mut ring = IntentRing::new(8);
            ring.push(make_intent(1, ActionPhase::Started, 0.1, 1));
            ring.push(make_intent(1, ActionPhase::Performed, 0.2, 2));
            ring.push(make_intent(1, ActionPhase::Canceled, 0.3, 3));
            assert_eq!(ring.get(0).unwrap().phase, ActionPhase::Canceled);
            assert_eq!(ring.get(1).unwrap().phase, ActionPhase::Performed);
            assert_eq!(ring.get(2).unwrap().phase, ActionPhase::Started);
        }

        #[test]
        fn overflow_wraps_and_overwrites_oldest() {
            let mut ring = IntentRing::new(3);
            ring.push(make_intent(1, ActionPhase::Started, 0.1, 1));
            ring.push(make_intent(1, ActionPhase::Performed, 0.2, 2));
            ring.push(make_intent(1, ActionPhase::Canceled, 0.3, 3));
            assert_eq!(ring.len(), 3);
            ring.push(make_intent(1, ActionPhase::Waiting, 0.4, 4));
            assert_eq!(ring.len(), 3);
            assert_eq!(ring.get(0).unwrap().phase, ActionPhase::Waiting);
            assert_eq!(ring.get(1).unwrap().phase, ActionPhase::Canceled);
            assert_eq!(ring.get(2).unwrap().phase, ActionPhase::Performed);
        }

        #[test]
        fn iter_yields_newest_to_oldest() {
            let mut ring = IntentRing::new(8);
            ring.push(make_intent(1, ActionPhase::Started, 0.1, 1));
            ring.push(make_intent(1, ActionPhase::Performed, 0.2, 2));
            ring.push(make_intent(1, ActionPhase::Canceled, 0.3, 3));
            let frames: Vec<u64> = ring.iter().map(|e| e.frame).collect();
            assert_eq!(frames, vec![3, 2, 1]);
        }

        #[test]
        fn iter_after_overflow_newest_to_oldest() {
            let mut ring = IntentRing::new(3);
            for frame in 1u64..=5 {
                ring.push(make_intent(
                    1,
                    ActionPhase::Started,
                    frame as f64 * 0.1,
                    frame,
                ));
            }
            let frames: Vec<u64> = ring.iter().map(|e| e.frame).collect();
            assert_eq!(frames, vec![5, 4, 3]);
        }

        #[test]
        fn clear_resets_len() {
            let mut ring = IntentRing::new(8);
            ring.push(make_intent(1, ActionPhase::Started, 0.1, 1));
            ring.push(make_intent(1, ActionPhase::Canceled, 0.2, 2));
            ring.clear();
            assert_eq!(ring.len(), 0);
            assert!(ring.get(0).is_none());
        }

        #[test]
        fn get_mut_allows_mutation() {
            let mut ring = IntentRing::new(8);
            ring.push(make_intent(1, ActionPhase::Started, 0.1, 1));
            ring.get_mut(0).unwrap().consumed = 0b11;
            assert_eq!(ring.get(0).unwrap().consumed, 0b11);
        }
    }

    mod intent_log {
        use super::*;

        #[test]
        fn was_pressed_this_frame_detects_started() {
            let mut log = IntentLog::new(16);
            log.push(make_intent(42, ActionPhase::Started, 1.0, 10));
            assert!(log.was_pressed_this_frame(ActionId(42), 10, None));
            assert!(!log.was_pressed_this_frame(ActionId(42), 11, None));
        }

        #[test]
        fn was_pressed_this_frame_false_for_unknown_action() {
            let log = IntentLog::new(16);
            assert!(!log.was_pressed_this_frame(ActionId(99), 1, None));
        }

        #[test]
        fn was_released_this_frame_detects_canceled() {
            let mut log = IntentLog::new(16);
            log.push(make_intent(1, ActionPhase::Started, 0.1, 1));
            log.push(make_intent(1, ActionPhase::Canceled, 0.5, 1));
            assert!(log.was_released_this_frame(ActionId(1), 1, None));
            assert!(!log.was_released_this_frame(ActionId(1), 2, None));
        }

        #[test]
        fn is_pressed_true_when_most_recent_is_started() {
            let mut log = IntentLog::new(16);
            log.push(make_intent(5, ActionPhase::Started, 0.1, 1));
            assert!(log.is_pressed(ActionId(5), None));
        }

        #[test]
        fn is_pressed_true_when_most_recent_is_performed() {
            let mut log = IntentLog::new(16);
            log.push(make_intent(5, ActionPhase::Performed, 0.2, 1));
            assert!(log.is_pressed(ActionId(5), None));
        }

        #[test]
        fn is_pressed_false_when_most_recent_is_canceled() {
            let mut log = IntentLog::new(16);
            log.push(make_intent(5, ActionPhase::Started, 0.1, 1));
            log.push(make_intent(5, ActionPhase::Canceled, 0.3, 2));
            assert!(!log.is_pressed(ActionId(5), None));
        }

        #[test]
        fn is_pressed_false_when_no_entries() {
            let log = IntentLog::new(16);
            assert!(!log.is_pressed(ActionId(7), None));
        }

        #[test]
        fn current_value_returns_most_recent_value() {
            let mut log = IntentLog::new(16);
            log.push(make_intent_value(
                3,
                ActionPhase::Performed,
                ActionValue::Axis(0.75),
                0.1,
                1,
            ));
            assert_eq!(
                log.current_value(ActionId(3), None),
                ActionValue::Axis(0.75)
            );
        }

        #[test]
        fn current_value_returns_default_when_no_entries() {
            let log = IntentLog::new(16);
            assert_eq!(log.current_value(ActionId(1), None), ActionValue::default());
        }

        #[test]
        fn consume_sets_bit_on_frame_entries() {
            let mut log = IntentLog::new(16);
            log.push(make_intent(1, ActionPhase::Started, 0.1, 5));
            log.push(make_intent(1, ActionPhase::Performed, 0.2, 5));
            log.push(make_intent(1, ActionPhase::Performed, 0.3, 6));
            log.consume(ActionId(1), 5, 0);
            assert!(!log.was_pressed_this_frame(ActionId(1), 5, Some(0)));
            assert!(!log.was_pressed_this_frame(ActionId(1), 6, Some(0)));
        }

        #[test]
        fn consume_does_not_affect_other_frames() {
            let mut log = IntentLog::new(16);
            log.push(make_intent(1, ActionPhase::Started, 0.1, 5));
            log.push(make_intent(1, ActionPhase::Started, 0.2, 6));
            log.consume(ActionId(1), 5, 0);
            assert!(!log.was_pressed_this_frame(ActionId(1), 5, Some(0)));
            assert!(log.was_pressed_this_frame(ActionId(1), 6, Some(0)));
        }

        #[test]
        fn consume_different_bits_are_independent() {
            let mut log = IntentLog::new(16);
            log.push(make_intent(1, ActionPhase::Started, 0.1, 1));
            log.consume(ActionId(1), 1, 0);
            assert!(!log.was_pressed_this_frame(ActionId(1), 1, Some(0)));
            assert!(log.was_pressed_this_frame(ActionId(1), 1, Some(1)));
        }

        #[test]
        fn was_performed_within_time_window() {
            let mut log = IntentLog::new(16);
            log.push(make_intent(10, ActionPhase::Started, 1.0, 1));
            log.push(make_intent(10, ActionPhase::Started, 2.0, 2));
            log.push(make_intent(10, ActionPhase::Started, 3.0, 3));
            assert!(log.was_performed_within(ActionId(10), 2.5, 1.0, None));
            assert!(!log.was_performed_within(ActionId(10), 2.5, 0.4, None));
        }

        #[test]
        fn was_released_within_time_window() {
            let mut log = IntentLog::new(16);
            log.push(make_intent(10, ActionPhase::Started, 1.0, 1));
            log.push(make_intent(10, ActionPhase::Canceled, 1.5, 1));
            assert!(log.was_released_within(ActionId(10), 2.0, 1.0, None));
            assert!(!log.was_released_within(ActionId(10), 2.0, 0.4, None));
        }

        #[test]
        fn press_count_within_window() {
            let mut log = IntentLog::new(32);
            log.push(make_intent(7, ActionPhase::Started, 0.5, 1));
            log.push(make_intent(7, ActionPhase::Canceled, 0.6, 1));
            log.push(make_intent(7, ActionPhase::Started, 1.0, 2));
            log.push(make_intent(7, ActionPhase::Canceled, 1.1, 2));
            log.push(make_intent(7, ActionPhase::Started, 1.4, 3));
            assert_eq!(log.press_count(ActionId(7), 1.5, 1.0, None), 3);
            assert_eq!(log.press_count(ActionId(7), 1.5, 0.3, None), 1);
        }

        #[test]
        fn phase_duration_returns_time_in_current_phase() {
            let mut log = IntentLog::new(16);
            log.push(make_intent(2, ActionPhase::Started, 1.0, 1));
            log.push(make_intent(2, ActionPhase::Performed, 1.5, 1));
            log.push(make_intent(2, ActionPhase::Performed, 2.0, 2));
            let duration = log.phase_duration(ActionId(2), 3.0);
            assert!(
                (duration - 1.5).abs() < 1e-6,
                "expected 1.5, got {duration}"
            );
        }

        #[test]
        fn phase_duration_returns_zero_for_unknown_action() {
            let log = IntentLog::new(16);
            assert_eq!(log.phase_duration(ActionId(99), 5.0), 0.0);
        }

        #[test]
        fn read_history_returns_entries_in_window_oldest_first() {
            let mut log = IntentLog::new(16);
            log.push(make_intent(4, ActionPhase::Started, 1.0, 1));
            log.push(make_intent(4, ActionPhase::Performed, 2.0, 2));
            log.push(make_intent(4, ActionPhase::Canceled, 3.0, 3));
            let history = log.read_history(ActionId(4), 3.0, 1.5);
            assert_eq!(history.len(), 2);
            assert_eq!(history[0].frame, 2);
            assert_eq!(history[1].frame, 3);
        }

        #[test]
        fn read_history_empty_for_unknown_action() {
            let log = IntentLog::new(16);
            assert!(log.read_history(ActionId(55), 1.0, 1.0).is_empty());
        }
    }
}

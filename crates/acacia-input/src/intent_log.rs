use crate::hash::HashMap;
use crate::mapping::source::{BindingSample, BindingSourceKey};
use acacia_core::{OverflowPolicy, RingBuffer};
use core::num::NonZeroUsize;
use serde::{Deserialize, Serialize};

use crate::control_path::ActionId;
use crate::types::{ActionPhase, InputValue};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct InputIntent {
    pub action_id: ActionId,
    pub phase: ActionPhase,
    pub value: InputValue,
    pub timestamp: f64,
    pub frame: u64,
    /// Device that produced this entry; injected snapshots may have none.
    pub device_id: Option<crate::InputDeviceId>,
    /// Monotonic within one user's log; assigned by `IntentLog::push`.
    pub sequence: u64,
}

impl Default for InputIntent {
    fn default() -> Self {
        Self {
            action_id: ActionId(0),
            phase: ActionPhase::Waiting,
            value: InputValue::default(),
            timestamp: 0.0,
            frame: 0,
            device_id: None,
            sequence: 0,
        }
    }
}

/// One action's latest intents, at least one; `get(0)` is the newest.
pub struct IntentRing {
    entries: RingBuffer<InputIntent>,
}

impl IntentRing {
    pub fn new(capacity: usize) -> Self {
        let capacity = NonZeroUsize::new(capacity).unwrap_or(NonZeroUsize::MIN);
        Self {
            entries: RingBuffer::new(capacity, OverflowPolicy::OverwriteOldest),
        }
    }

    pub fn push(&mut self, intent: InputIntent) {
        // A full ring drops its oldest intent, so the push always lands.
        let _ = self.entries.push(intent);
    }

    pub fn get(&self, index: usize) -> Option<&InputIntent> {
        let len = self.entries.len();
        (index < len).then(|| &self.entries[len - 1 - index])
    }

    pub fn get_mut(&mut self, index: usize) -> Option<&mut InputIntent> {
        let len = self.entries.len();
        if index >= len {
            return None;
        }
        Some(&mut self.entries[len - 1 - index])
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get_newest(&self) -> Option<&InputIntent> {
        self.get(0)
    }

    /// Newest first.
    pub fn iter(&self) -> impl Iterator<Item = &InputIntent> {
        (0..self.entries.len()).rev().map(|index| &self.entries[index])
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

struct LiveActionValue {
    phase: ActionPhase,
    value: InputValue,
    actuated: bool,
}

pub struct IntentLog {
    sequence: u64,
    sample_order: u64,
    action_devices: HashMap<ActionId, crate::InputDeviceId>,
    sample_deltas: crate::hash::HashSet<ActionId>,
    passthrough_values: HashMap<ActionId, HashMap<BindingSourceKey, InputValue>>,
    live_sources: HashMap<ActionId, Vec<BindingSample>>,
    live_values: HashMap<ActionId, LiveActionValue>,
    rings: HashMap<ActionId, IntentRing>,
    default_capacity: usize,
}

impl IntentLog {
    pub fn new(capacity: usize) -> Self {
        Self {
            sample_deltas: crate::hash::HashSet::default(),
            sample_order: 0,
            sequence: 0,
            action_devices: HashMap::default(),
            passthrough_values: HashMap::default(),
            live_values: HashMap::default(),
            live_sources: HashMap::default(),
            rings: HashMap::default(),
            default_capacity: capacity,
        }
    }

    pub fn push(&mut self, mut intent: InputIntent) {
        self.sequence = self.sequence.checked_add(1).expect("input intent sequence exhausted");
        intent.sequence = self.sequence;
        self.live_values.insert(
            intent.action_id,
            LiveActionValue {
                phase: intent.phase,
                value: intent.value.clone(),
                actuated: matches!(intent.phase, ActionPhase::Started | ActionPhase::Performed),
            },
        );
        let cap = self.default_capacity;
        self.rings
            .entry(intent.action_id)
            .or_insert_with(|| IntentRing::new(cap))
            .push(intent);
    }

    pub fn was_pressed_this_frame(&self, action_id: ActionId, frame: u64) -> bool {
        let Some(ring) = self.rings.get(&action_id) else {
            return false;
        };
        ring.iter().any(|e| e.frame == frame && e.phase == ActionPhase::Started)
    }

    pub fn was_released_this_frame(&self, action_id: ActionId, frame: u64) -> bool {
        let Some(ring) = self.rings.get(&action_id) else {
            return false;
        };
        ring.iter()
            .any(|e| e.frame == frame && e.phase == ActionPhase::Canceled)
    }

    pub fn was_performed_this_frame(&self, action_id: ActionId, frame: u64) -> bool {
        let Some(ring) = self.rings.get(&action_id) else {
            return false;
        };
        ring.iter()
            .any(|e| e.frame == frame && e.phase == ActionPhase::Performed)
    }

    /// The action's phase in `frame`: started or canceled when it changed
    /// in that frame, performed while it holds a value, waiting otherwise.
    pub fn phase(&self, action_id: ActionId, frame: u64) -> ActionPhase {
        if self.current_value(action_id).button() {
            if self.was_pressed_this_frame(action_id, frame) {
                ActionPhase::Started
            } else {
                ActionPhase::Performed
            }
        } else if self.was_released_this_frame(action_id, frame) {
            ActionPhase::Canceled
        } else {
            ActionPhase::Waiting
        }
    }

    pub fn is_pressed(&self, action_id: ActionId) -> bool {
        self.live_values.get(&action_id).is_some_and(|state| state.actuated)
    }

    pub fn current_value(&self, action_id: ActionId) -> InputValue {
        self.live_values
            .get(&action_id)
            .map(|state| state.value.clone())
            .unwrap_or_default()
    }

    pub(crate) fn set_current_value(&mut self, action_id: ActionId, value: InputValue, actuated: bool) {
        let phase = self.current_phase(action_id);
        self.live_values
            .insert(action_id, LiveActionValue { phase, value, actuated });
    }

    pub fn was_performed_within(&self, action_id: ActionId, timestamp: f64, window: f64) -> bool {
        let Some(ring) = self.rings.get(&action_id) else {
            return false;
        };
        let start = timestamp - window;
        ring.iter()
            .any(|e| e.phase == ActionPhase::Performed && e.timestamp >= start && e.timestamp <= timestamp)
    }

    /// Whether the `steps` actions performed in that order, the last at most
    /// `window` seconds before `timestamp` and each earlier step at most
    /// `window` seconds before the next. A step repeated in `steps` needs a
    /// performance of its own.
    pub fn performed_in_order(&self, steps: &[ActionId], timestamp: f64, window: f64) -> bool {
        let mut time = timestamp;
        let mut sequence = u64::MAX;
        for step in steps.iter().rev() {
            let Some(found) = self.rings.get(step).and_then(|ring| {
                ring.iter().find(|entry| {
                    entry.phase == ActionPhase::Performed
                        && entry.sequence < sequence
                        && entry.timestamp <= time
                        && entry.timestamp >= time - window
                })
            }) else {
                return false;
            };
            time = found.timestamp;
            sequence = found.sequence;
        }
        true
    }

    pub fn was_released_within(&self, action_id: ActionId, timestamp: f64, window: f64) -> bool {
        let Some(ring) = self.rings.get(&action_id) else {
            return false;
        };
        let start = timestamp - window;
        ring.iter()
            .any(|e| e.phase == ActionPhase::Canceled && e.timestamp >= start && e.timestamp <= timestamp)
    }

    pub fn press_count(&self, action_id: ActionId, timestamp: f64, window: f64) -> u32 {
        let Some(ring) = self.rings.get(&action_id) else {
            return 0;
        };
        let start = timestamp - window;
        ring.iter()
            .filter(|e| e.phase == ActionPhase::Started && e.timestamp >= start && e.timestamp <= timestamp)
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

    /// Retained intents after `since`, oldest first, without consuming them.
    /// Per-action ring capacity bounds retention; slow readers may miss overwritten entries.
    pub fn read_trace(&self, since: u64) -> Vec<InputIntent> {
        let mut entries: Vec<_> = self
            .rings
            .values()
            .flat_map(IntentRing::iter)
            .filter(|entry| entry.sequence > since)
            .cloned()
            .collect();
        entries.sort_by_key(|entry| entry.sequence);
        entries
    }

    pub(crate) fn preserve_sequence_from(&mut self, previous: &Self) {
        self.sequence = previous.sequence;
    }

    pub fn read_history(&self, action_id: ActionId, timestamp: f64, window: f64) -> Vec<InputIntent> {
        let Some(ring) = self.rings.get(&action_id) else {
            return Vec::new();
        };
        let start = timestamp - window;
        let mut entries: Vec<InputIntent> = ring
            .iter()
            .filter(|e| e.timestamp >= start && e.timestamp <= timestamp)
            .cloned()
            .collect();
        entries.reverse();
        entries
    }

    pub(crate) fn set_sample_delta(&mut self, action: ActionId, is_delta: bool) {
        if is_delta {
            self.sample_deltas.insert(action);
        } else {
            self.sample_deltas.remove(&action);
        }
    }

    pub(crate) fn sample_is_delta(&self, action: ActionId) -> bool {
        self.sample_deltas.contains(&action)
    }

    pub(crate) fn reset_sample_deltas(&mut self) {
        self.sample_deltas.clear();
    }

    pub(crate) fn set_sample_order(&mut self, order: u64) {
        self.sample_order = order;
    }

    pub(crate) fn sample_order(&self) -> u64 {
        self.sample_order
    }

    pub(crate) fn set_action_device(&mut self, action: ActionId, device: Option<crate::InputDeviceId>) {
        if let Some(device) = device {
            self.action_devices.insert(action, device);
        } else {
            self.action_devices.remove(&action);
        }
    }

    pub(crate) fn action_device(&self, action: ActionId) -> Option<crate::InputDeviceId> {
        self.action_devices.get(&action).copied()
    }

    pub(crate) fn reset_action_devices(&mut self) {
        self.action_devices.clear();
    }

    pub fn current_phase(&self, action: ActionId) -> ActionPhase {
        self.live_values
            .get(&action)
            .map_or(ActionPhase::Waiting, |state| state.phase)
    }

    pub(crate) fn set_current_phase(&mut self, action: ActionId, phase: ActionPhase) {
        if let Some(state) = self.live_values.get_mut(&action) {
            state.phase = phase;
        }
    }

    pub(crate) fn passthrough_action_ids(&self) -> impl Iterator<Item = ActionId> + '_ {
        self.passthrough_values.keys().copied()
    }

    pub(crate) fn take_passthrough_values(&mut self, action: ActionId) -> HashMap<BindingSourceKey, InputValue> {
        self.passthrough_values.remove(&action).unwrap_or_default()
    }

    pub(crate) fn set_passthrough_values(&mut self, action: ActionId, values: HashMap<BindingSourceKey, InputValue>) {
        self.passthrough_values.insert(action, values);
    }

    pub(crate) fn clear_passthrough_values(&mut self, action: ActionId) {
        self.passthrough_values.remove(&action);
    }

    pub(crate) fn clear_binding_samples(&mut self, action: ActionId) {
        self.live_sources.remove(&action);
    }

    pub(crate) fn binding_samples(&self, action: ActionId) -> Vec<BindingSample> {
        self.live_sources.get(&action).cloned().unwrap_or_default()
    }

    pub(crate) fn set_binding_samples(&mut self, action: ActionId, samples: Vec<BindingSample>) {
        if self.is_pressed(action) {
            self.live_sources.insert(action, samples);
        } else {
            self.live_sources.remove(&action);
        }
    }

    pub(crate) fn actuated_action_ids(&self) -> impl Iterator<Item = ActionId> + '_ {
        self.live_values
            .iter()
            .filter_map(|(id, state)| state.actuated.then_some(*id))
    }
}

#[cfg(test)]
#[path = "tests/intent_log/mod.rs"]
mod tests;

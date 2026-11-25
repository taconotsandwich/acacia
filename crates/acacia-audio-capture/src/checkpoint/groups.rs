use super::queue::CapturedQueue;

use super::*;

use acacia_audio_capture_api::RecordedGroupGate;
use acacia_audio_voice::voice::group::GroupStart;

use acacia_audio_core::AudioError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedGroupCheckpoint {
    pub id: u64,
    pub initial: RecordedGroupGate,
    pub outcome: RecordedGroupGate,
}

#[derive(Debug)]
struct Captured {
    gate: Arc<GroupStart>,
    initial: RecordedGroupGate,
}

#[derive(Debug)]
pub(super) struct Groups {
    captured: CapturedQueue<Captured>,
}

fn gates(mixer: &MixerEngine) -> impl Iterator<Item = &Arc<GroupStart>> {
    mixer
        .active_voices
        .slots()
        .iter()
        .flatten()
        .chain(
            mixer
                .scheduled_voices
                .slots()
                .iter()
                .flatten()
                .map(|entry| &entry.voice),
        )
        .filter_map(|voice| voice.group_start.as_ref())
        .chain(
            mixer
                .checkpoint_transitions()
                .iter()
                .flatten()
                .flat_map(|group| {
                    std::iter::once(&group.start)
                        .chain(group.bridge.iter().map(|bridge| &bridge.start))
                }),
        )
}

impl Groups {
    pub(super) fn new(memory: &acacia_audio_core::AudioMemory) -> Result<Self, AudioError> {
        Ok(Self {
            captured: CapturedQueue::new(
                acacia_audio_mixer::mixer::voice_table::MAX_VIRTUAL_VOICES * 4,
                memory,
            )?,
        })
    }

    pub(super) fn bytes(mixer: &MixerEngine) -> usize {
        // Reserve retained metadata for every reference, conservatively counting
        // shared gates again. Deduplication happens when exporting off-thread.
        gates(mixer)
            .count()
            .saturating_mul(std::mem::size_of::<RecordedGroupCheckpoint>())
    }
    test_access! {

        pub(super) fn capture(&self, mixer: &MixerEngine) -> bool {
            for gate in gates(mixer) {
                if !self.captured.push(Captured {
                    gate: Arc::clone(gate),
                    initial: gate.recorded(),
                }) {
                    return false;
                }
            }
            true
        }
    }

    pub(super) fn restore(&self, state: &mut RecordedMixerState) -> bool {
        if !state.groups.is_empty() {
            return false;
        }
        let mut captured = self.captured.snapshot().iter();
        let mut groups = BTreeMap::new();
        let ids = state
            .active
            .iter()
            .chain(&state.scheduled)
            .flatten()
            .filter_map(|voice| voice.group_start)
            .chain(
                state
                    .transitions
                    .iter()
                    .flatten()
                    .filter_map(|transition| transition.checkpoint)
                    .flat_map(|state| {
                        std::iter::once(state.start).chain(state.bridge.map(|bridge| bridge.start))
                    }),
            );
        for id in ids {
            let Some(saved) = captured.next() else {
                return false;
            };
            if saved.gate.id != id {
                return false;
            }
            // Every member uses the first observed initial state. A control
            // thread may cancel between visiting two members of the same group.
            groups.entry(id).or_insert_with(|| RecordedGroupCheckpoint {
                id,
                initial: saved.initial,
                outcome: saved.gate.recorded(),
            });
        }
        if captured.next().is_some() {
            return false;
        }
        state.groups = groups.into_values().collect();
        true
    }
}

pub(crate) fn prepare(
    recorded: &[RecordedGroupCheckpoint],
    frame: u64,
    transitions: &[Option<crate::RecordedTransition>],
    failed: Arc<acacia_audio_capture_api::ReplayFailure>,
    memory: &acacia_audio_core::AudioMemory,
) -> Result<BTreeMap<u64, Arc<GroupStart>>, AudioError> {
    if recorded.len() > acacia_audio_mixer::mixer::voice_table::MAX_VIRTUAL_VOICES * 4 {
        return Err(super::super::replay::invalid("too many checkpoint groups"));
    }
    let mut result = BTreeMap::new();
    let mut decisions = BTreeMap::new();
    for transition in transitions.iter().flatten() {
        let state = transition
            .checkpoint
            .ok_or_else(|| super::super::replay::invalid("missing transition history"))?;
        let values = std::iter::once((state.start, transition.readiness)).chain(
            state
                .bridge
                .zip(transition.bridge.as_ref())
                .map(|(state, bridge)| (state.start, bridge.readiness)),
        );
        for (id, decision) in values {
            if decisions.insert(id, decision).is_some() {
                return Err(super::super::replay::invalid(
                    "duplicate transition gate owner",
                ));
            }
        }
    }
    for group in recorded {
        if group.id == 0 || result.contains_key(&group.id) {
            return Err(super::super::replay::invalid(
                "invalid checkpoint group identity",
            ));
        }
        let mut gate = GroupStart::from_checkpoint(group.initial, group.outcome, frame, memory)?;
        if let Some(decision) = decisions.remove(&group.id) {
            gate.readiness =
                acacia_audio_capture_api::DecisionTrace::replay(decision, Arc::clone(&failed))?;
        }
        result.insert(group.id, Arc::new(gate));
    }
    if !decisions.is_empty() {
        return Err(super::super::replay::invalid("missing transition gate"));
    }
    Ok(result)
}

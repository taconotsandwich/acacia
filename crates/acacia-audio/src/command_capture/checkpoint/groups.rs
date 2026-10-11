use super::*;
use crate::{AudioError, RecordedGroupGate, voice::group::GroupStart};
use std::{collections::BTreeMap, sync::OnceLock};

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
    sender: crossbeam_channel::Sender<Captured>,
    receiver: crossbeam_channel::Receiver<Captured>,
    saved: OnceLock<Vec<Captured>>,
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
    pub(super) fn new() -> Self {
        let (sender, receiver) =
            crossbeam_channel::bounded(crate::mixer::voice_table::MAX_VIRTUAL_VOICES * 4);
        Self {
            sender,
            receiver,
            saved: OnceLock::new(),
        }
    }

    pub(super) fn bytes(mixer: &MixerEngine) -> usize {
        // Reserve retained metadata for every reference, conservatively counting
        // shared gates again. Deduplication happens when exporting off-thread.
        gates(mixer)
            .count()
            .saturating_mul(std::mem::size_of::<RecordedGroupCheckpoint>())
    }

    pub(super) fn capture(&self, mixer: &MixerEngine) -> bool {
        for gate in gates(mixer) {
            if self
                .sender
                .try_send(Captured {
                    gate: Arc::clone(gate),
                    initial: gate.recorded(),
                })
                .is_err()
            {
                return false;
            }
        }
        true
    }

    pub(super) fn restore(&self, state: &mut RecordedMixerState) -> bool {
        if !state.groups.is_empty() {
            return false;
        }
        let captured = self
            .saved
            .get_or_init(|| self.receiver.try_iter().collect());
        let mut captured = captured.iter();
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
    failed: Arc<crate::command_capture::graph_replay::ReplayFailure>,
) -> Result<BTreeMap<u64, Arc<GroupStart>>, AudioError> {
    if recorded.len() > crate::mixer::voice_table::MAX_VIRTUAL_VOICES * 4 {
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
        let mut gate = GroupStart::from_checkpoint(group.initial, group.outcome, frame)?;
        if let Some(decision) = decisions.remove(&group.id) {
            gate.readiness =
                super::super::decision::DecisionTrace::replay(decision, Arc::clone(&failed))?;
        }
        result.insert(group.id, Arc::new(gate));
    }
    if !decisions.is_empty() {
        return Err(super::super::replay::invalid("missing transition gate"));
    }
    Ok(result)
}

use super::*;
use crate::{
    AudioError, RecordedGroupGate, VoiceId, mixer::state::ActiveVoice, voice::group::GroupStart,
};
use std::{collections::BTreeMap, sync::OnceLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedGroupCheckpoint {
    pub id: u64,
    pub initial: RecordedGroupGate,
    pub outcome: RecordedGroupGate,
}

#[derive(Debug)]
struct Captured {
    voice: VoiceId,
    gate: Arc<GroupStart>,
    initial: RecordedGroupGate,
}

#[derive(Debug)]
pub(super) struct Groups {
    sender: crossbeam_channel::Sender<Captured>,
    receiver: crossbeam_channel::Receiver<Captured>,
    saved: OnceLock<Vec<Captured>>,
}

fn voices(mixer: &MixerEngine) -> impl Iterator<Item = &ActiveVoice> {
    mixer.active_voices.slots().iter().flatten().chain(
        mixer
            .scheduled_voices
            .slots()
            .iter()
            .flatten()
            .map(|entry| &entry.voice),
    )
}

impl Groups {
    pub(super) fn new() -> Self {
        let (sender, receiver) =
            crossbeam_channel::bounded(crate::mixer::voice_table::MAX_VIRTUAL_VOICES * 2);
        Self {
            sender,
            receiver,
            saved: OnceLock::new(),
        }
    }

    pub(super) fn bytes(mixer: &MixerEngine) -> usize {
        // Reserve retained metadata for every reference, conservatively counting
        // shared gates again. Deduplication happens when exporting off-thread.
        voices(mixer)
            .filter(|voice| voice.group_start.is_some())
            .count()
            .saturating_mul(std::mem::size_of::<RecordedGroupCheckpoint>())
    }

    pub(super) fn capture(&self, mixer: &MixerEngine) -> bool {
        for voice in voices(mixer) {
            if let Some(gate) = &voice.group_start
                && self
                    .sender
                    .try_send(Captured {
                        voice: voice.id,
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
        for voice in state.active.iter().chain(&state.scheduled).flatten() {
            let Some(id) = voice.group_start else {
                continue;
            };
            let Some(saved) = captured.next() else {
                return false;
            };
            if saved.voice != voice.voice.playback.voice_id || saved.gate.id != id {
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
) -> Result<BTreeMap<u64, Arc<GroupStart>>, AudioError> {
    if recorded.len() > crate::mixer::voice_table::MAX_VIRTUAL_VOICES * 2 {
        return Err(super::super::replay::invalid("too many checkpoint groups"));
    }
    let mut result = BTreeMap::new();
    for group in recorded {
        if group.id == 0 || result.contains_key(&group.id) {
            return Err(super::super::replay::invalid(
                "invalid checkpoint group identity",
            ));
        }
        result.insert(
            group.id,
            Arc::new(GroupStart::from_checkpoint(
                group.initial,
                group.outcome,
                frame,
            )?),
        );
    }
    Ok(result)
}

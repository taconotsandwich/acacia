use super::*;
use crate::{analyzers::MixerAnalyzerTrace, observations::InputCaptureBuffer};

use acacia_audio_capture_api::AnalyzerTrace;
use acacia_audio_effects::DspSnapshotError;
use acacia_audio_mixer::mixer::topology::MAX_BUSES;
use acacia_audio_mixer::mixer::voice_table::MAX_VIRTUAL_VOICES;

#[derive(Debug)]
pub(super) struct Analyzers {
    input: Arc<InputCaptureBuffer>,
    retired: crossbeam_channel::Sender<Box<dyn AnalyzerTrace>>,
    _retained: crossbeam_channel::Receiver<Box<dyn AnalyzerTrace>>,
    _storage: acacia_audio_core::memory::MemoryReservation,
}

impl Analyzers {
    pub(super) fn new(
        input: Arc<InputCaptureBuffer>,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, acacia_audio_core::AudioError> {
        // One attachment per slot in the bus graph, active/scheduled tables,
        // and pending transitions. Retired traces die with the checkpoint on
        // the control thread, even if its predecessor capture has been dropped.
        let capacity = MAX_BUSES * acacia_audio_analysis::MAX_BUS_ANALYZERS
            + 3 * MAX_VIRTUAL_VOICES * acacia_audio_pcm::MAX_SUBSCRIPTIONS;
        let storage = super::queue::reserve::<Box<dyn AnalyzerTrace>>(capacity, 0, memory)?;
        let (retired, retained) = crossbeam_channel::bounded(capacity);
        Ok(Self {
            input,
            retired,
            _retained: retained,
            _storage: storage,
        })
    }

    pub(super) fn attach(&self, mixer: &mut MixerEngine) -> bool {
        for analyzer in mixer.checkpoint_analyzers_mut() {
            let Some(recording) = analyzer.recording_mut() else {
                return false;
            };
            let next = Box::new(MixerAnalyzerTrace::capture(&self.input));
            if let Some(old) = recording.replace_trace(Some(next))
                && let Err(error) = self.retired.try_send(old)
            {
                recording.replace_trace(Some(error.into_inner()));
                return false;
            }
        }
        true
    }
}

pub(super) fn size(mixer: &MixerEngine) -> Result<usize, DspSnapshotError> {
    mixer
        .checkpoint_analyzers()
        .try_fold(0usize, |bytes, analyzer| {
            if analyzer.recording().is_none() {
                return Err(DspSnapshotError::Unsupported);
            }
            let length = analyzer.snapshot_size()?;
            bytes
                .checked_add(16)
                .and_then(|bytes| bytes.checked_add(length))
                .ok_or(DspSnapshotError::InvalidState)
        })
}

pub(super) fn write(mixer: &MixerEngine, output: &mut dyn Write) -> Result<(), DspSnapshotError> {
    for analyzer in mixer.checkpoint_analyzers() {
        let id = analyzer
            .recording()
            .and_then(|recording| recording.identity())
            .ok_or(DspSnapshotError::InvalidState)?;
        let length = analyzer.snapshot_size()?;
        output
            .write_all(&id.to_le_bytes())
            .and_then(|()| output.write_all(&(length as u64).to_le_bytes()))
            .map_err(|_| DspSnapshotError::WriteFailed)?;
        if analyzer.write_snapshot(output)? != length {
            return Err(DspSnapshotError::InvalidState);
        }
    }
    Ok(())
}

pub(super) fn restore(state: &mut RecordedMixerState, mut bytes: &[u8]) -> bool {
    for saved in state.analyzers_mut() {
        let Some(history) = &mut saved.history else {
            return false;
        };
        if !history.is_empty() || bytes.len() < 16 {
            return false;
        }
        let id = u64::from_le_bytes(bytes[..8].try_into().expect("checked header"));
        let Ok(length) = usize::try_from(u64::from_le_bytes(
            bytes[8..16].try_into().expect("checked header"),
        )) else {
            return false;
        };
        bytes = &bytes[16..];
        if id != saved.id || length > bytes.len() {
            return false;
        }
        history.extend_from_slice(&bytes[..length]);
        bytes = &bytes[length..];
    }
    bytes.is_empty()
}

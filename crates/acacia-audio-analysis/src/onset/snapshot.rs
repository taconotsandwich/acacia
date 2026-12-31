use super::*;

use crate::RecordedAnalysisDefinition;
use crate::snapshot;
use acacia_audio_effects::AudioProcessorSnapshotError;

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct State<D = AudioOnsetOptions, S = Vec<u8>, R = Vec<f32>> {
    options: D,
    spectrum: S,
    detector: detect::State<R>,
    shared: shared::State,
    sample_rate: u32,
    next_sample: Option<u64>,
}

type BorrowedState<'a> = State<&'a AudioOnsetOptions, snapshot::BorrowedAnalyzerSnapshot<'a>, &'a [f32]>;

impl OnsetAnalyzer {
    fn options(&self) -> &AudioOnsetOptions {
        let RecordedAnalysisDefinition::Onset { options, .. } = self.detector.recording.definition() else {
            unreachable!("onset recipe");
        };
        options
    }

    fn snapshot(&self) -> Result<BorrowedState<'_>, AudioProcessorSnapshotError> {
        Ok(State {
            options: self.options(),
            spectrum: snapshot::BorrowedAnalyzerSnapshot::new(&self.spectrum)?,
            detector: self.detector.snapshot(),
            shared: self.shared.snapshot(),
            sample_rate: self.sample_rate,
            next_sample: self.next_sample,
        })
    }

    pub(super) fn saved_size(&self) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::size(self.name(), self.snapshot()?)
    }
    pub(super) fn write_saved(&self, output: &mut dyn std::io::Write) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::write(self.name(), self.snapshot()?, output)
    }
    pub(super) fn restore_saved(&mut self, input: &[u8]) -> Result<(), AudioProcessorSnapshotError> {
        let state: State = snapshot::read(self.name(), input)?;
        if &state.options != self.options()
            || state.sample_rate != self.sample_rate
            || !state.shared.valid(self.sample_rate)
            || !self.detector.valid_snapshot(&state.detector)
        {
            return Err(AudioProcessorSnapshotError::InvalidState);
        }
        self.spectrum.restore_snapshot(&state.spectrum)?;
        self.detector.restore(state.detector);
        self.shared.restore(state.shared);
        self.next_sample = state.next_sample;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/onset/snapshot.rs"]
mod tests;

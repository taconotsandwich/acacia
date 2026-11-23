use super::*;

use crate::RecordedAnalyzerDefinition;
use crate::analysis::snapshot;
use crate::command_capture::processor_snapshot::BorrowedSnapshot;
use acacia_audio_dsp::DspSnapshotError;

use serde::{Deserialize, Serialize};
test_access! {

#[derive(Serialize, Deserialize)]
struct State<D = OnsetOptions, S = Vec<u8>, R = Vec<f32>> {
    options: D,
    spectrum: S,
    detector: detect::State<R>,
    shared: shared::State,
    sample_rate: u32,
    next_sample: Option<u64>,
}
}

type BorrowedState<'a> = State<&'a OnsetOptions, BorrowedSnapshot<'a>, &'a [f32]>;

impl OnsetAnalyzer {
    fn options(&self) -> &OnsetOptions {
        let RecordedAnalyzerDefinition::Onset { options, .. } =
            self.detector.recording.definition()
        else {
            unreachable!("onset recipe");
        };
        options
    }
    test_access! {

        fn snapshot(&self) -> Result<BorrowedState<'_>, DspSnapshotError> {
            Ok(State {
                options: self.options(),
                spectrum: BorrowedSnapshot::analyzer(&self.spectrum)?,
                detector: self.detector.snapshot(),
                shared: self.shared.snapshot(),
                sample_rate: self.sample_rate,
                next_sample: self.next_sample,
            })
        }
    }

    pub(super) fn saved_size(&self) -> Result<usize, DspSnapshotError> {
        snapshot::size(self.name(), self.snapshot()?)
    }
    pub(super) fn write_saved(
        &self,
        output: &mut dyn std::io::Write,
    ) -> Result<usize, DspSnapshotError> {
        snapshot::write(self.name(), self.snapshot()?, output)
    }
    pub(super) fn restore_saved(&mut self, input: &[u8]) -> Result<(), DspSnapshotError> {
        let state: State = snapshot::read(self.name(), input)?;
        if &state.options != self.options()
            || state.sample_rate != self.sample_rate
            || !state.shared.valid(self.sample_rate)
            || !self.detector.valid_snapshot(&state.detector)
        {
            return Err(DspSnapshotError::InvalidState);
        }
        self.spectrum.restore_snapshot(&state.spectrum)?;
        self.detector.restore(state.detector);
        self.shared.restore(state.shared);
        self.next_sample = state.next_sample;
        Ok(())
    }
}

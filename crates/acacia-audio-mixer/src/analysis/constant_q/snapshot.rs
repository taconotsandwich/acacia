use super::*;

use crate::analysis::snapshot;
use crate::analysis::snapshot::WindowState;
use crate::command_capture::RecordedAnalyzerDefinition;
use acacia_audio_effects::DspSnapshotError;

use serde::{Deserialize, Serialize};
test_access! {

#[derive(Serialize, Deserialize)]
struct State<O = ConstantQOptions, R = Vec<f32>> {
    options: O,
    sample_rate: u32,
    window: WindowState<R>,
}
}

impl ConstantQAnalyzer {
    fn options(&self) -> &ConstantQOptions {
        let RecordedAnalyzerDefinition::ConstantQ { options, .. } = self.recording.definition()
        else {
            unreachable!()
        };
        options
    }
    test_access! {
        fn snapshot(&self) -> State<&ConstantQOptions, &[f32]> {
            State {
                options: self.options(),
                sample_rate: self.shared.sample_rate,
                window: WindowState {
                    ring: &self.ring,
                    head: self.head,
                    since_hop: self.since_hop,
                    magnitudes: &self.magnitudes,
                    phases: &self.phases,
                    sequence: self.shared.sequence.load(Ordering::Relaxed),
                    dsp_sample: self.shared.dsp_sample.load(Ordering::Relaxed),
                },
            }
        }
    }

    pub(super) fn saved_size(&self) -> Result<usize, DspSnapshotError> {
        snapshot::size(self.name(), self.snapshot())
    }
    pub(super) fn write_saved(
        &self,
        output: &mut dyn std::io::Write,
    ) -> Result<usize, DspSnapshotError> {
        snapshot::write(self.name(), self.snapshot(), output)
    }
    pub(super) fn restore_saved(&mut self, input: &[u8]) -> Result<(), DspSnapshotError> {
        let state: State = snapshot::read(self.name(), input)?;
        if state.options != *self.options()
            || state.sample_rate != self.shared.sample_rate
            || !state
                .window
                .valid(self.ring.len(), self.magnitudes.len(), self.hop)
        {
            return Err(DspSnapshotError::InvalidState);
        }
        let window = state.window;
        self.ring.copy_from_slice(&window.ring);
        self.head = window.head;
        self.since_hop = window.since_hop;
        self.magnitudes.copy_from_slice(&window.magnitudes);
        self.phases.copy_from_slice(&window.phases);
        for (to, from) in self.shared.magnitudes.iter().zip(&window.magnitudes) {
            to.store(from.to_bits(), Ordering::Relaxed);
        }
        for (to, from) in self.shared.phases.iter().zip(&window.phases) {
            to.store(from.to_bits(), Ordering::Relaxed);
        }
        self.shared
            .dsp_sample
            .store(window.dsp_sample, Ordering::Relaxed);
        self.shared
            .sequence
            .store(window.sequence, Ordering::Release);
        self.recording.used();
        Ok(())
    }
}

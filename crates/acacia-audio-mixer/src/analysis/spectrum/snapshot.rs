use super::*;

use crate::analysis::snapshot;
use crate::analysis::snapshot::WindowState;
use crate::command_capture::RecordedAnalyzerDefinition;
use acacia_audio_effects::DspSnapshotError;

use serde::{Deserialize, Serialize};
test_access! {

#[derive(Serialize, Deserialize)]
struct State<O = SpectrumOptions, R = Vec<f32>> {
    options: O,
    prepared_rate: u32,
    window: WindowState<R>,
    published_rate: u32,
    rms: u32,
}
}

impl SpectrumAnalyzer {
    fn options(&self) -> (&SpectrumOptions, u32) {
        let RecordedAnalyzerDefinition::Spectrum {
            options,
            sample_rate,
        } = self.recording.definition()
        else {
            unreachable!()
        };
        (options, *sample_rate)
    }
    test_access! {

        fn snapshot(&self) -> State<&SpectrumOptions, &[f32]> {
            let (options, prepared_rate) = self.options();
            State {
                options,
                prepared_rate,
                window: WindowState {
                    ring: &self.ring,
                    head: self.head,
                    since_hop: self.since_hop,
                    magnitudes: &self.magnitudes,
                    phases: &self.phases,
                    sequence: self.shared.sequence.load(Ordering::Relaxed),
                    dsp_sample: self.shared.dsp_sample.load(Ordering::Relaxed),
                },
                published_rate: self.shared.sample_rate.load(Ordering::Relaxed),
                rms: self.shared.rms.load(Ordering::Relaxed),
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
        let (options, rate) = self.options();
        let rms = f32::from_bits(state.rms);
        if state.options != *options
            || state.prepared_rate != rate
            || !state
                .window
                .valid(self.ring.len(), self.magnitudes.len(), self.hop)
            || !rms.is_finite()
            || rms < 0.0
            || (state.window.sequence != 0 && !(1..=384000).contains(&state.published_rate))
        {
            return Err(DspSnapshotError::InvalidState);
        }
        let window = state.window;
        self.ring.copy_from_slice(&window.ring);
        self.head = window.head;
        self.since_hop = window.since_hop;
        self.magnitudes.copy_from_slice(&window.magnitudes);
        self.phases.copy_from_slice(&window.phases);
        for (to, from) in self.shared.bins.iter().zip(&window.magnitudes) {
            to.store(from.to_bits(), Ordering::Relaxed);
        }
        for (to, from) in self.shared.phases.iter().zip(&window.phases) {
            to.store(from.to_bits(), Ordering::Relaxed);
        }
        self.shared
            .sample_rate
            .store(state.published_rate, Ordering::Relaxed);
        self.shared.rms.store(state.rms, Ordering::Relaxed);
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

#[cfg(test)]
#[path = "../../tests/analysis/spectrum/snapshot.rs"]
mod tests;

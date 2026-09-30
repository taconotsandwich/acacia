use super::Vocoder;
use crate::dsp::DspSnapshotError;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub(crate) struct VocoderState<F = Vec<f32>, D = Vec<f64>> {
    length: usize,
    hop: usize,
    fraction: f64,
    advance: usize,
    initialized: bool,
    phase_accum: D,
    prev_phase: D,
    overlap: F,
    weight: F,
}

impl Vocoder {
    pub(in crate::time_pitch) fn snapshot_state(&self) -> impl Serialize + '_ {
        VocoderState {
            length: self.window.len(),
            hop: self.hop,
            fraction: self.fraction,
            advance: self.advance,
            initialized: self.initialized,
            phase_accum: &self.phase_accum,
            prev_phase: &self.prev_phase,
            overlap: &self.overlap,
            weight: &self.weight,
        }
    }

    pub(in crate::time_pitch) fn restore_state(
        &mut self,
        saved: VocoderState,
    ) -> Result<(), DspSnapshotError> {
        let length = self.window.len();
        let phases = |value: &f64| value.is_finite() && value.abs() <= std::f64::consts::PI;
        let previous =
            |value: &f64| value.is_finite() && value.abs() <= f64::from(std::f32::consts::PI);
        if saved.length != length
            || saved.hop != self.hop
            || !(0.0..1.0).contains(&saved.fraction)
            || saved.advance > saved.hop * super::super::MAX_STRETCH as usize + 1
            || (!saved.initialized && (saved.advance != 0 || saved.fraction != 0.0))
            || saved.phase_accum.len() != self.phase_accum.len()
            || !saved.phase_accum.iter().all(phases)
            || saved.prev_phase.len() != self.prev_phase.len()
            || !saved.prev_phase.iter().all(previous)
            || saved.overlap.len() != length
            || !saved.overlap.iter().all(|value| value.is_finite())
            || saved.weight.len() != length
            || !saved
                .weight
                .iter()
                .all(|value| value.is_finite() && *value >= 0.0)
        {
            return Err(DspSnapshotError::InvalidState);
        }
        self.phase_accum.copy_from_slice(&saved.phase_accum);
        self.prev_phase.copy_from_slice(&saved.prev_phase);
        self.overlap.copy_from_slice(&saved.overlap);
        self.weight.copy_from_slice(&saved.weight);
        self.fraction = saved.fraction;
        self.advance = saved.advance;
        self.initialized = saved.initialized;
        Ok(())
    }
}

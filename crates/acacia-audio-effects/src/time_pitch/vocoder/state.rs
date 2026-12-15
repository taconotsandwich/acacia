use super::Vocoder;
use crate::effects::{AudioProcessorSnapshotError, snapshot::Reader};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct VocoderState<F = Vec<f32>, D = Vec<f64>> {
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

    pub(in crate::time_pitch) fn read_state(
        &mut self,
        reader: &mut Reader<'_>,
        apply: bool,
    ) -> Result<(), AudioProcessorSnapshotError> {
        let length: usize = reader.read()?;
        let hop: usize = reader.read()?;
        let fraction: f64 = reader.read()?;
        let advance: usize = reader.read()?;
        let initialized: bool = reader.read()?;
        if length != self.window.len()
            || hop != self.hop
            || !(0.0..1.0).contains(&fraction)
            || advance > hop * super::super::MAX_STRETCH as usize + 1
            || (!initialized && (advance != 0 || fraction != 0.0))
        {
            return Err(AudioProcessorSnapshotError::InvalidState);
        }
        let phases = |_: usize, value: f64| value.is_finite() && value.abs() <= std::f64::consts::PI;
        let accumulated = reader.sequence(self.phase_accum.len(), phases)?;
        let previous = reader.sequence(self.prev_phase.len(), |_, value: f64| {
            value.is_finite() && value.abs() <= f64::from(std::f32::consts::PI)
        })?;
        let overlap = reader.samples(length)?;
        let weight = reader.sequence(length, |_, value: f32| value.is_finite() && value >= 0.0)?;
        if apply {
            accumulated.copy_to(&mut self.phase_accum);
            previous.copy_to(&mut self.prev_phase);
            overlap.copy_to(&mut self.overlap);
            weight.copy_to(&mut self.weight);
            self.fraction = fraction;
            self.advance = advance;
            self.initialized = initialized;
        }
        Ok(())
    }
}

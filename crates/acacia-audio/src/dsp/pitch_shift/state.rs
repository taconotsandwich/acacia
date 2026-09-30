use super::*;
use crate::time_pitch::TimePitchState;

#[derive(serde::Serialize, serde::Deserialize)]
struct PitchShiftState<P = TimePitchState, B = Vec<f32>> {
    values: [f32; 2],
    channels: usize,
    processor: P,
    dry: B,
    elapsed: u64,
    pristine_unity: bool,
}

impl PitchShift {
    pub(super) fn snapshot_state(&self) -> impl serde::Serialize + '_ {
        PitchShiftState {
            values: self.values,
            channels: self.channels,
            processor: self.processor.snapshot_state(),
            dry: self.dry.as_ref(),
            elapsed: self.elapsed,
            pristine_unity: self.pristine_unity,
        }
    }

    pub(super) fn restore_state(&mut self, input: &[u8]) -> Result<(), DspSnapshotError> {
        let saved: PitchShiftState = snapshot::read(self.kind(), input)?;
        if !snapshot::parameters(&saved.values, Self::PARAMS)
            || saved.channels != self.channels
            || saved.dry.len() != self.dry.len()
            || !saved.dry.iter().all(|value| value.is_finite())
            || saved.elapsed != saved.processor.input_frames()
        {
            return Err(DspSnapshotError::InvalidState);
        }
        let processor = self.processor.restored(saved.processor)?;
        self.values = saved.values;
        self.processor = processor;
        self.dry = saved.dry.into_boxed_slice();
        self.elapsed = saved.elapsed;
        self.pristine_unity = saved.pristine_unity;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/dsp/snapshots/pitch_shift_state.rs"]
mod tests;

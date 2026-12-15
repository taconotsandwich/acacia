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

    pub(super) fn restore_state(&mut self, input: &[u8]) -> Result<(), AudioProcessorSnapshotError> {
        let mut reader = snapshot::Reader::new(self.kind(), input)?;
        let values: [f32; 2] = reader.read()?;
        let channels: usize = reader.read()?;
        let processor = self.processor.read_snapshot(&mut reader)?;
        let dry = reader.samples(self.dry.len())?;
        let elapsed = reader.read()?;
        let pristine_unity = reader.read()?;
        reader.finish()?;
        if !snapshot::parameters(&values, Self::PARAMS)
            || channels != self.channels
            || elapsed != processor.input_frames()
        {
            return Err(AudioProcessorSnapshotError::InvalidState);
        }
        self.values = values;
        self.processor.restore_snapshot(processor);
        dry.copy_to(&mut self.dry);
        self.elapsed = elapsed;
        self.pristine_unity = pristine_unity;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/effects/snapshots/pitch_shift_state.rs"]
mod tests;

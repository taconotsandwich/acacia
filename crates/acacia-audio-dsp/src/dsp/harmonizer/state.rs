use super::*;

#[derive(serde::Serialize)]
struct HarmonizerState<P, B> {
    values: [f32; 5],
    channels: usize,
    voices: [P; VOICES],
    dry: B,
    elapsed: u64,
    pristine_unity: [bool; VOICES],
}

impl Harmonizer {
    pub(super) fn snapshot_state(&self) -> impl serde::Serialize + '_ {
        HarmonizerState {
            values: self.values,
            channels: self.channels,
            voices: [
                self.voices[0].snapshot_state(),
                self.voices[1].snapshot_state(),
            ],
            dry: self.dry.as_ref(),
            elapsed: self.elapsed,
            pristine_unity: self.pristine_unity,
        }
    }

    pub(super) fn restore_state(&mut self, input: &[u8]) -> Result<(), DspSnapshotError> {
        let mut reader = snapshot::Reader::new(self.kind(), input)?;
        let values: [f32; 5] = reader.read()?;
        let channels: usize = reader.read()?;
        let first = self.voices[0].read_snapshot(&mut reader)?;
        let second = self.voices[1].read_snapshot(&mut reader)?;
        let dry = reader.samples(self.dry.len())?;
        let elapsed = reader.read()?;
        let pristine_unity = reader.read()?;
        reader.finish()?;
        if !snapshot::parameters(&values, Self::PARAMS)
            || channels != self.channels
            || elapsed != first.input_frames()
            || elapsed != second.input_frames()
        {
            return Err(DspSnapshotError::InvalidState);
        }
        self.values = values;
        let [voice_1, voice_2] = &mut self.voices;
        voice_1.restore_snapshot(first);
        voice_2.restore_snapshot(second);
        dry.copy_to(&mut self.dry);
        self.elapsed = elapsed;
        self.pristine_unity = pristine_unity;
        Ok(())
    }
}

use super::*;
use acacia_audio_effects::DspSnapshotError;
test_access! {

#[derive(Serialize, Deserialize)]
struct State<G> {
    options: GranularOptions,
    channels: usize,
    rate: u32,
    samples: usize,
    grains: G,
    position: f64,
    seek_target: f64,
    seek_left: u64,
    spawn_phase: f64,
    noise: u32,
    dropped: u64,
    keyed_off: bool,
}
}

impl Granulator {
    test_access! {
        fn snapshot(&self) -> State<&[Option<Grain>]> {
            State {
                options: self.options,
                channels: self.channels,
                rate: self.rate,
                samples: self.data.len(),
                grains: &self.grains,
                position: self.position,
                seek_target: self.seek_target,
                seek_left: self.seek_left,
                spawn_phase: self.spawn_phase,
                noise: self.noise,
                dropped: self.dropped,
                keyed_off: self.keyed_off,
            }
        }
    }

    pub(crate) fn snapshot_size(&self) -> Result<usize, DspSnapshotError> {
        postcard::experimental::serialized_size(&(*b"GRAN", self.snapshot()))
            .map_err(|_| DspSnapshotError::InvalidState)
    }

    pub(crate) fn write_snapshot(
        &self,
        output: &mut dyn std::io::Write,
    ) -> Result<usize, DspSnapshotError> {
        acacia_audio_effects::dsp::snapshot::write_value((*b"GRAN", self.snapshot()), output)
    }

    pub(crate) fn load_snapshot(&mut self, bytes: &[u8]) -> Result<(), DspSnapshotError> {
        let mut reader = acacia_audio_effects::dsp::snapshot::Reader::with_header(*b"GRAN", bytes)?;
        let state = State {
            options: reader.read()?,
            channels: reader.read()?,
            rate: reader.read()?,
            samples: reader.read()?,
            grains: reader.sequence(self.grains.len(), |_, grain: Option<Grain>| {
                grain.is_none_or(|grain| {
                    grain.position.is_finite()
                        && grain.step.is_finite()
                        && grain.step.abs() <= 64.0 * f64::from(self.rate)
                        && grain.frames >= 2
                        && grain.age < grain.frames
                        && grain.gains.iter().all(|gain| (0.0..=4.0).contains(gain))
                })
            })?,
            position: reader.read()?,
            seek_target: reader.read()?,
            seek_left: reader.read()?,
            spawn_phase: reader.read()?,
            noise: reader.read()?,
            dropped: reader.read()?,
            keyed_off: reader.read()?,
        };
        reader.finish()?;
        if state.options != self.options
            || state.channels != self.channels
            || state.rate != self.rate
            || state.samples != self.data.len()
            || !state.position.is_finite()
            || !(-1.0..=self.frames()).contains(&state.position)
            || !(0.0..=self.frames()).contains(&state.seek_target)
            || !(0.0..=1001.0).contains(&state.spawn_phase)
            || state.noise == 0
        {
            return Err(DspSnapshotError::InvalidState);
        }
        state.grains.copy_to(&mut self.grains);
        self.position = state.position;
        self.seek_target = state.seek_target;
        self.seek_left = state.seek_left;
        self.spawn_phase = state.spawn_phase;
        self.noise = state.noise;
        self.dropped = state.dropped;
        self.keyed_off = state.keyed_off;
        self.publish();
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../../tests/voice/granular_snapshot.rs"]
mod tests;

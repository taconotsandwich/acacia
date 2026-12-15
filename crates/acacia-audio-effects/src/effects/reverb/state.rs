use super::*;

#[derive(serde::Serialize, serde::Deserialize)]
struct ReverbState<B> {
    values: [f32; 5],
    sample_rate: u32,
    channels: usize,
    channel_gains: B,
    line_capacity: usize,
    lines: B,
    line_lengths: [usize; LINE_COUNT],
    line_write: usize,
    damping_state: B,
    damping_coefficient: f32,
    feedback_gains: [f32; LINE_COUNT],
    pre_delay_capacity: usize,
    pre_delay: B,
    pre_delay_frames: usize,
    pre_delay_position: usize,
}

impl Reverb {
    pub(super) fn snapshot_state(&self) -> impl serde::Serialize + '_ {
        ReverbState {
            values: self.values,
            sample_rate: self.sample_rate,
            channels: self.channels,
            channel_gains: self.channel_gains.as_slice(),
            line_capacity: self.line_capacity,
            lines: self.lines.as_ref(),
            line_lengths: self.line_lengths,
            line_write: self.line_write,
            damping_state: self.damping_state.as_ref(),
            damping_coefficient: self.damping_coefficient,
            feedback_gains: self.feedback_gains,
            pre_delay_capacity: self.pre_delay_capacity,
            pre_delay: self.pre_delay.as_ref(),
            pre_delay_frames: self.pre_delay_frames,
            pre_delay_position: self.pre_delay_position,
        }
    }

    pub(super) fn restore_state(&mut self, input: &[u8]) -> Result<(), AudioProcessorSnapshotError> {
        let mut reader = snapshot::Reader::new(self.kind(), input)?;
        let saved = ReverbState {
            values: reader.read()?,
            sample_rate: reader.read()?,
            channels: reader.read()?,
            channel_gains: reader.samples(MAX_CHANNELS)?,
            line_capacity: reader.read()?,
            lines: reader.samples(self.lines.len())?,
            line_lengths: reader.read()?,
            line_write: reader.read()?,
            damping_state: reader.samples(LINE_COUNT)?,
            damping_coefficient: reader.read()?,
            feedback_gains: reader.read()?,
            pre_delay_capacity: reader.read()?,
            pre_delay: reader.samples(self.pre_delay.len())?,
            pre_delay_frames: reader.read()?,
            pre_delay_position: reader.read()?,
        };
        reader.finish()?;
        let mut channel_gains = [0.0; MAX_CHANNELS];
        saved.channel_gains.copy_to(&mut channel_gains);
        if !snapshot::parameters(&saved.values, Self::PARAMS)
            || saved.channels != self.channels
            || saved.line_capacity != self.line_capacity
            || saved.line_write >= saved.line_capacity
            || !saved
                .line_lengths
                .iter()
                .all(|length| (1..saved.line_capacity).contains(length))
            || !(0.0..=0.8).contains(&saved.damping_coefficient)
            || !saved
                .feedback_gains
                .iter()
                .chain(&channel_gains)
                .all(|value| (0.0..=1.0).contains(value))
            || saved.pre_delay_capacity != self.pre_delay_capacity
            || saved.pre_delay_position >= saved.pre_delay_capacity
            || saved.pre_delay_frames
                != frames_for_ms(saved.values[Self::PRE_DELAY_MS], saved.sample_rate).min(saved.pre_delay_capacity - 1)
        {
            return Err(AudioProcessorSnapshotError::InvalidState);
        }
        self.values = saved.values;
        self.sample_rate = saved.sample_rate;
        self.channel_gains = channel_gains;
        saved.lines.copy_to(&mut self.lines);
        self.line_lengths = saved.line_lengths;
        self.line_write = saved.line_write;
        saved.damping_state.copy_to(&mut self.damping_state);
        self.damping_coefficient = saved.damping_coefficient;
        self.feedback_gains = saved.feedback_gains;
        saved.pre_delay.copy_to(&mut self.pre_delay);
        self.pre_delay_frames = saved.pre_delay_frames;
        self.pre_delay_position = saved.pre_delay_position;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/effects/snapshots/reverb_state.rs"]
mod tests;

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

    pub(super) fn restore_state(&mut self, input: &[u8]) -> Result<(), DspSnapshotError> {
        let saved: ReverbState<Vec<f32>> = snapshot::read(self.kind(), input)?;
        let channel_gains: [f32; MAX_CHANNELS] = saved
            .channel_gains
            .try_into()
            .map_err(|_| DspSnapshotError::InvalidState)?;
        if !snapshot::parameters(&saved.values, Self::PARAMS)
            || saved.channels != self.channels
            || saved.line_capacity != self.line_capacity
            || saved.lines.len() != self.lines.len()
            || saved.line_write >= saved.line_capacity
            || !saved
                .line_lengths
                .iter()
                .all(|length| (1..saved.line_capacity).contains(length))
            || saved.damping_state.len() != LINE_COUNT
            || !(0.0..=0.8).contains(&saved.damping_coefficient)
            || !saved
                .feedback_gains
                .iter()
                .chain(&channel_gains)
                .all(|value| (0.0..=1.0).contains(value))
            || saved.pre_delay_capacity != self.pre_delay_capacity
            || saved.pre_delay.len() != self.pre_delay.len()
            || saved.pre_delay_position >= saved.pre_delay_capacity
            || saved.pre_delay_frames
                != frames_for_ms(saved.values[Self::PRE_DELAY_MS], saved.sample_rate)
                    .min(saved.pre_delay_capacity - 1)
            || !saved
                .lines
                .iter()
                .chain(&saved.damping_state)
                .chain(&saved.pre_delay)
                .all(|value| value.is_finite())
        {
            return Err(DspSnapshotError::InvalidState);
        }
        self.values = saved.values;
        self.sample_rate = saved.sample_rate;
        self.channel_gains = channel_gains;
        self.lines = saved.lines.into_boxed_slice();
        self.line_lengths = saved.line_lengths;
        self.line_write = saved.line_write;
        self.damping_state = saved.damping_state.into_boxed_slice();
        self.damping_coefficient = saved.damping_coefficient;
        self.feedback_gains = saved.feedback_gains;
        self.pre_delay = saved.pre_delay.into_boxed_slice();
        self.pre_delay_frames = saved.pre_delay_frames;
        self.pre_delay_position = saved.pre_delay_position;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/dsp/snapshots/reverb_state.rs"]
mod tests;

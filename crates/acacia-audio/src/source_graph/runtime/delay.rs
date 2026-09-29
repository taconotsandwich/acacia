use super::{GraphSignal, Sample};

#[derive(Debug)]
pub(super) struct History {
    signal: GraphSignal,
    channels: usize,
    samples: Box<[u32]>,
    cursor: usize,
}

impl History {
    pub(super) fn new(signal: GraphSignal, frames: u32) -> Self {
        let channels = match signal {
            GraphSignal::Audio { channels } => usize::from(channels),
            _ => 1,
        };
        Self {
            signal,
            channels,
            samples: vec![0; frames as usize * channels].into_boxed_slice(),
            cursor: 0,
        }
    }

    pub(super) fn read(&self) -> Sample {
        let words = &self.samples[self.cursor..self.cursor + self.channels];
        match self.signal {
            GraphSignal::Audio { .. } => {
                let mut frame = [0.0; crate::MAX_AUDIO_CHANNELS];
                for (sample, word) in frame.iter_mut().zip(words) {
                    *sample = f32::from_bits(*word);
                }
                Sample::Audio(frame)
            }
            GraphSignal::Float => Sample::Float(f32::from_bits(words[0])),
            GraphSignal::Integer => Sample::Integer(words[0] as i32),
            GraphSignal::Boolean => Sample::Boolean(words[0] != 0),
            GraphSignal::Trigger => Sample::Trigger(words[0] != 0),
        }
    }

    pub(super) fn push(&mut self, value: Sample) {
        let words = &mut self.samples[self.cursor..self.cursor + self.channels];
        match value {
            Sample::Audio(frame) => {
                for (word, sample) in words.iter_mut().zip(frame) {
                    *word = sample.to_bits();
                }
            }
            Sample::Float(value) => words[0] = value.to_bits(),
            Sample::Integer(value) => words[0] = value as u32,
            Sample::Boolean(value) | Sample::Trigger(value) => words[0] = u32::from(value),
        }
        self.cursor = (self.cursor + self.channels) % self.samples.len();
    }
}

#[cfg(test)]
#[path = "../../tests/source_graph_delay.rs"]
mod tests;

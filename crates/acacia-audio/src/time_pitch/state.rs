use super::vocoder::state::VocoderState;
use super::*;
use crate::dsp::DspSnapshotError;
use serde::{Deserialize, Serialize, Serializer, ser::SerializeSeq};

#[derive(Serialize, Deserialize)]
pub(crate) struct TimePitchState<
    V = Vec<VocoderState>,
    W = Vec<Vec<f32>>,
    F = Vec<f32>,
    S = VecDeque<Segment>,
    P = VecDeque<SourcePosition>,
    O = VecDeque<f32>,
> {
    format: u32,
    channels: usize,
    sample_rate: u32,
    window: usize,
    hop: usize,
    vocoders: V,
    windows: W,
    filled: usize,
    input_frames: u64,
    stretched: F,
    synthesis_end: f64,
    output_fraction: f64,
    segments: S,
    output: O,
    positions: P,
}

const FORMAT: u32 = 0x41545001;

struct Vocoders<'a>(&'a [Vocoder]);

impl Serialize for Vocoders<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut sequence = serializer.serialize_seq(Some(self.0.len()))?;
        for vocoder in self.0 {
            sequence.serialize_element(&vocoder.snapshot_state())?;
        }
        sequence.end()
    }
}

impl TimePitchProcessor {
    pub(crate) fn snapshot_state(&self) -> impl Serialize + '_ {
        TimePitchState {
            format: FORMAT,
            channels: self.channels,
            sample_rate: self.sample_rate,
            window: self.window,
            hop: self.hop,
            vocoders: Vocoders(&self.vocoders),
            windows: &self.windows,
            filled: self.filled,
            input_frames: self.input_frames,
            stretched: &self.stretched,
            synthesis_end: self.synthesis_end,
            output_fraction: self.output_fraction,
            segments: &self.segments,
            output: &self.output,
            positions: &self.positions,
        }
    }

    pub(crate) fn restored(&self, saved: TimePitchState) -> Result<Self, DspSnapshotError> {
        saved.validate(self)?;
        let mut result = Self::new(self.channels, self.sample_rate, self.window);
        for (destination, state) in result.vocoders.iter_mut().zip(saved.vocoders) {
            destination.restore_state(state)?;
        }
        for (destination, window) in result.windows.iter_mut().zip(saved.windows) {
            destination.copy_from_slice(&window);
        }
        result.filled = saved.filled;
        result.input_frames = saved.input_frames;
        result.stretched.clear();
        result.stretched.extend(saved.stretched);
        result.synthesis_end = saved.synthesis_end;
        result.output_fraction = saved.output_fraction;
        result.segments.extend(saved.segments);
        result.output.extend(saved.output);
        result.positions.extend(saved.positions);
        Ok(result)
    }
}

impl TimePitchState {
    pub(crate) fn input_frames(&self) -> u64 {
        self.input_frames
    }

    pub(crate) fn retains_source_positions_since(&self, first: u64) -> bool {
        self.positions
            .iter()
            .chain(self.segments.iter().map(|segment| &segment.source))
            .all(|position| position.frame >= first as f64)
    }

    fn validate(&self, destination: &TimePitchProcessor) -> Result<(), DspSnapshotError> {
        let expected_filled = if self.input_frames < destination.window as u64 {
            self.input_frames as usize
        } else {
            destination.window - destination.hop
                + ((self.input_frames - destination.window as u64) % destination.hop as u64)
                    as usize
        };
        let valid_shape = self.format == FORMAT
            && self.channels == destination.channels
            && self.sample_rate == destination.sample_rate
            && self.window == destination.window
            && self.hop == destination.hop
            && self.vocoders.len() == self.channels
            && self.windows.len() == self.channels
            && self.windows.iter().all(|window| {
                window.len() == self.window && window.iter().all(|value| value.is_finite())
            })
            && self.filled == expected_filled
            && self.stretched.len() <= destination.stretched.capacity()
            && self.stretched.len() >= MAX_FILTER_LOOKAHEAD * destination.channels
            && self.stretched.len().is_multiple_of(destination.channels)
            && self.segments.len() <= destination.segments.capacity()
            && self.output.len() <= destination.output.capacity()
            && self.positions.len() <= destination.positions.capacity()
            && self.output.len() == self.positions.len() * destination.channels;
        let valid_scalars = self.input_frames <= 1 << 53
            && self.synthesis_end.is_finite()
            && self.synthesis_end >= 0.0
            && self.synthesis_end
                <= (self.stretched.len() / destination.channels + MAX_FILTER_LOOKAHEAD) as f64
            && (0.0..1.0).contains(&self.output_fraction)
            && self
                .stretched
                .iter()
                .chain(&self.output)
                .all(|value| value.is_finite());
        let valid_positions = self
            .positions
            .iter()
            .all(|position| self.valid_position(position));
        let valid_segments = self.segments.iter().all(|segment| {
            segment.position.is_finite()
                && (0.0..=self.synthesis_end).contains(&segment.position)
                && (1..=destination.hop * 4 + 1).contains(&segment.frames)
                && (MIN_RATE..=MAX_RATE).contains(&segment.pitch)
                && self.valid_position(&segment.source)
        });
        let pending_frames = self
            .segments
            .iter()
            .try_fold(0usize, |count, segment| count.checked_add(segment.frames));
        let bounded_pending =
            pending_frames.is_some_and(|frames| frames <= MAX_FILTER_LOOKAHEAD * 4 + 2);
        if valid_shape && valid_scalars && valid_positions && valid_segments && bounded_pending {
            Ok(())
        } else {
            Err(DspSnapshotError::InvalidState)
        }
    }

    fn valid_position(&self, position: &SourcePosition) -> bool {
        position.frame.is_finite()
            && (0.0..=self.input_frames as f64).contains(&position.frame)
            && (MIN_RATE..=MAX_RATE).contains(&position.step)
    }
}

#[cfg(test)]
#[path = "../tests/time_pitch_state.rs"]
mod tests;

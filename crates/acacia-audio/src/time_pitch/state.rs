use super::vocoder::state::VocoderState;
use super::*;
use crate::dsp::DspSnapshotError;
use serde::{Deserialize, Serialize, Serializer, ser::SerializeSeq};

mod reader;
pub(crate) use reader::Snapshot;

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
}

#[cfg(test)]
#[path = "../tests/time_pitch_state.rs"]
mod tests;

use super::super::mapping::SourceMapState;
use super::*;
use crate::{DspSnapshotError, time_pitch::TimePitchState};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct State<C = TimePitchState, M = SourceMapState, F = Vec<f32>, P = Vec<f64>> {
    options: TimeStretchOptions,
    channels: usize,
    sample_rate: u32,
    read_frame: u64,
    emitted_position: f64,
    core: C,
    input_frames: u64,
    source_end: Option<u64>,
    ended: bool,
    last_input: SourceFrame,
    mapping: M,
    samples: F,
    positions: P,
    next_position: f64,
}

impl PreparedTimeStretch {
    fn snapshot_state(&self) -> impl Serialize + '_ {
        State {
            options: self.options,
            channels: self.channels,
            sample_rate: self.sample_rate,
            read_frame: self.read_frame,
            emitted_position: self.emitted_position,
            core: self.core.snapshot_state(),
            input_frames: self.input_frames,
            source_end: self.source_end,
            ended: self.ended,
            last_input: self.last_input,
            mapping: self.mapping.snapshot_state(self.input_frames),
            samples: &self.samples,
            positions: &self.positions,
            next_position: self.next_position,
        }
    }

    pub(crate) fn snapshot_size(&self) -> Result<usize, DspSnapshotError> {
        postcard::experimental::serialized_size(&self.snapshot_state())
            .map_err(|_| DspSnapshotError::InvalidState)
    }

    pub(crate) fn write_snapshot(
        &self,
        output: &mut dyn std::io::Write,
    ) -> Result<usize, DspSnapshotError> {
        crate::dsp::snapshot::write_value(self.snapshot_state(), output)
    }

    pub(crate) fn needs_snapshot(&self) -> bool {
        self.input_frames != 0 || self.read_frame != 0 || self.emitted_position != 0.0 || self.ended
    }

    pub(crate) fn restore_snapshot(&mut self, bytes: &[u8]) -> Result<(), DspSnapshotError> {
        let (saved, remaining): (State, _) =
            postcard::take_from_bytes(bytes).map_err(|_| DspSnapshotError::InvalidState)?;
        if !remaining.is_empty() || !self.valid_state(&saved) {
            return Err(DspSnapshotError::InvalidState);
        }
        let core = self.core.restored(saved.core)?;
        let mut mapping = SourceMap::new();
        mapping.restore_state(saved.mapping, saved.input_frames)?;
        if saved.input_frames > 0 && mapping.get(saved.input_frames - 1) != saved.last_input {
            return Err(DspSnapshotError::InvalidState);
        }
        self.options = saved.options;
        self.read_frame = saved.read_frame;
        self.emitted_position = saved.emitted_position;
        self.core = core;
        self.input_frames = saved.input_frames;
        self.source_end = saved.source_end;
        self.ended = saved.ended;
        self.last_input = saved.last_input;
        self.mapping = mapping;
        self.samples.clear();
        self.samples.extend(saved.samples);
        self.positions.clear();
        self.positions.extend(saved.positions);
        self.next_position = saved.next_position;
        Ok(())
    }

    fn valid_state(&self, saved: &State) -> bool {
        let first = saved
            .input_frames
            .saturating_sub(super::super::mapping::CAPACITY as u64);
        let valid_position = |position: f64| {
            position.is_finite()
                && position >= first as f64
                && (position < saved.input_frames as f64
                    || (saved.input_frames == 0 && position == 0.0))
        };
        saved.options.validate().is_ok()
            && saved.options.quality == self.options.quality
            && saved.channels == self.channels
            && saved.sample_rate == self.sample_rate
            && saved.emitted_position.is_finite()
            && saved.emitted_position >= 0.0
            && saved.input_frames == saved.core.input_frames()
            && saved.core.retains_source_positions_since(first)
            && saved.source_end.is_none_or(|end| end <= saved.input_frames)
            && (!saved.ended || saved.source_end.is_some())
            && saved.last_input.valid_snapshot()
            && saved.positions.len() <= PCM_CAPACITY
            && saved.samples.len() == saved.positions.len() * self.channels
            && saved.samples.iter().all(|value| value.is_finite())
            && saved.positions.iter().copied().all(valid_position)
            && valid_position(saved.next_position)
    }
}

#[cfg(test)]
#[path = "../../../tests/voice/time_stretch_state.rs"]
mod tests;

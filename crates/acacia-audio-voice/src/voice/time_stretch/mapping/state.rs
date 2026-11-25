use super::*;
use acacia_audio_effects::DspSnapshotError;

use acacia_audio_effects::dsp::snapshot::Sequence;

use serde::{Deserialize, Serialize, Serializer, ser::SerializeSeq};
test_access! {

#[derive(Serialize, Deserialize)]
pub(crate) struct SourceMapState<F = Vec<SourceFrame>> {
    first: u64,
    frames: F,
}
}

struct Frames<'a> {
    map: &'a SourceMap,
    range: std::ops::Range<u64>,
}

impl Serialize for Frames<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut sequence =
            serializer.serialize_seq(Some((self.range.end - self.range.start) as usize))?;
        for index in self.range.clone() {
            sequence.serialize_element(&self.map.get(index))?;
        }
        sequence.end()
    }
}

impl SourceMap {
    pub(in crate::voice::time_stretch) fn snapshot_state(
        &self,
        input_frames: u64,
    ) -> impl Serialize + '_ {
        let first = input_frames.saturating_sub(self.frames.len() as u64);
        SourceMapState {
            first,
            frames: Frames {
                map: self,
                range: first..input_frames,
            },
        }
    }

    pub(in crate::voice::time_stretch) fn read_snapshot<'a>(
        &self,
        reader: &mut acacia_audio_effects::dsp::snapshot::Reader<'a>,
        input_frames: u64,
    ) -> Result<SourceMapState<Sequence<'a, SourceFrame>>, DspSnapshotError> {
        let count = input_frames.min(self.frames.len() as u64);
        let first = reader.read()?;
        if first != input_frames - count {
            return Err(DspSnapshotError::InvalidState);
        }
        let frames = reader.sequence(count as usize, |_, frame: SourceFrame| {
            frame.valid_snapshot()
        })?;
        Ok(SourceMapState { first, frames })
    }

    pub(in crate::voice::time_stretch) fn restore_state(
        &mut self,
        saved: SourceMapState<Sequence<'_, SourceFrame>>,
    ) {
        self.reset();
        for (offset, frame) in saved.frames.iter().enumerate() {
            self.push(saved.first + offset as u64, frame);
        }
    }
}

impl SourceFrame {
    pub(in crate::voice::time_stretch) fn valid_snapshot(&self) -> bool {
        [
            self.start,
            self.end,
            self.advanced,
            self.loop_start,
            self.loop_end,
        ]
        .into_iter()
        .all(|value| value.is_finite() && value >= 0.0)
            && (0.0..=1.0).contains(&self.advanced)
            && self.stream.is_none_or(|stream| stream.route < 2)
    }
}

impl SourceMapState<Sequence<'_, SourceFrame>> {
    pub(in crate::voice::time_stretch) fn last_frame(&self) -> Option<SourceFrame> {
        self.frames.iter().last()
    }
}

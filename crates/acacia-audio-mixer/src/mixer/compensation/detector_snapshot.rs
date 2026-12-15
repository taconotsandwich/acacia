use super::*;
use acacia_audio_effects::AudioProcessorSnapshotError;

use acacia_audio_effects::effects::snapshot::Reader;
use acacia_audio_effects::effects::snapshot::Sequence;

use serde::{Deserialize, Serialize, Serializer, ser::SerializeSeq};
#[derive(Serialize, Deserialize)]
pub(super) struct History<S> {
    timeline: KeyHistory,
    samples: S,
}

pub(super) struct Histories<'a>(pub &'a LatencyCompensation);

impl Serialize for Histories<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let value = self.0;
        let stride = value.history_stride();
        let start = value.lines.len() * value.stride;
        let mut sequence = serializer.serialize_seq(Some(value.bus_count))?;
        for (bus, timeline) in value.key_history[..value.bus_count].iter().enumerate() {
            sequence.serialize_element(&(!timeline.range.is_empty()).then(|| History {
                timeline: timeline.clone(),
                samples: &value.memory[start + bus * stride..start + (bus + 1) * stride],
            }))?;
        }
        sequence.end()
    }
}
pub(super) fn validate<'a>(
    reader: &mut Reader<'a>,
    preparation: CompensationPreparation,
) -> Result<&'a [u8], AudioProcessorSnapshotError> {
    if reader.read::<usize>()? != preparation.buses {
        return Err(AudioProcessorSnapshotError::InvalidState);
    }
    let start = reader.remaining();
    for _ in 0..preparation.buses {
        read(reader, preparation)?;
    }
    Ok(&start[..start.len() - reader.remaining().len()])
}

fn read<'a>(
    reader: &mut Reader<'a>,
    preparation: CompensationPreparation,
) -> Result<Option<History<Sequence<'a, f32>>>, AudioProcessorSnapshotError> {
    if !reader.read::<bool>()? {
        return Ok(None);
    }
    let timeline: KeyHistory = reader.read()?;
    let frames = preparation.frames as usize + preparation.max_frames * 2;
    if timeline.range.is_empty()
        || timeline.range.end - timeline.range.start > frames as u64
        || timeline.latency > preparation.frames as usize
    {
        return Err(AudioProcessorSnapshotError::InvalidState);
    }
    let samples = reader.samples(frames * preparation.channels)?;
    Ok(Some(History { timeline, samples }))
}

impl LatencyCompensation {
    pub(super) fn restore_histories(&mut self, bytes: &[u8]) -> Result<(), AudioProcessorSnapshotError> {
        let preparation = self.preparation();
        let stride = self.history_stride();
        let start = self.lines.len() * self.stride;
        let mut reader = Reader::from_bytes(bytes);
        for bus in 0..self.bus_count {
            if let Some(history) = read(&mut reader, preparation)? {
                self.key_history[bus] = history.timeline;
                history
                    .samples
                    .copy_to(&mut self.memory[start + bus * stride..start + (bus + 1) * stride]);
            }
        }
        reader.finish()
    }
}

#[cfg(test)]
pub(super) type TestHistory = History<Vec<f32>>;

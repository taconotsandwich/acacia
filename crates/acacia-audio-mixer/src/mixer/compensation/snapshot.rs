use super::*;
use acacia_audio_effects::DspSnapshotError;

use acacia_audio_effects::dsp::snapshot::Reader;
use acacia_audio_effects::dsp::snapshot::Sequence;

use serde::{Deserialize, Serialize, Serializer, ser::SerializeSeq};
test_access! {

#[derive(Serialize, Deserialize)]
struct State<L, P, H> {
    preparation: CompensationPreparation,
    lines: L,
    histories: H,
    downstream: P,
    path: P,
    active: bool,
    enabled: bool,
    processed: bool,
    meter: u64,
}
}

type BorrowedState<'a> = State<&'a [u8], Sequence<'a, usize>, &'a [u8]>;

#[derive(Serialize, Deserialize)]
struct Line<M> {
    key: RouteKey,
    cursor: usize,
    samples: M,
}
test_access! {

struct Lines<'a>(&'a LatencyCompensation);
}

impl Serialize for Lines<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let saved = self.0;
        let mut sequence = serializer.serialize_seq(Some(saved.lines.len()))?;
        for (index, line) in saved.lines.iter().enumerate() {
            let offset = index * saved.stride;
            sequence.serialize_element(&line.key.map(|key| Line {
                key,
                cursor: line.cursor,
                samples: &saved.memory[offset..offset + line.delay],
            }))?;
        }
        sequence.end()
    }
}

impl LatencyCompensation {
    test_access! {
        fn snapshot(&self) -> State<Lines<'_>, &[usize], super::detector_snapshot::Histories<'_>> {
            State {
                preparation: self.preparation(),
                lines: Lines(self),
                histories: super::detector_snapshot::Histories(self),
                downstream: &self.downstream,
                path: &self.path,
                active: self.active,
                enabled: self.enabled,
                processed: self.processed,
                meter: self.meter.value.load(Ordering::Acquire),
            }
        }
    }

    pub(crate) fn snapshot_size(&self) -> Result<usize, DspSnapshotError> {
        postcard::experimental::serialized_size(&(*b"LCMP", self.snapshot()))
            .map_err(|_| DspSnapshotError::InvalidState)
    }
    test_access! {

        pub(crate) fn write_snapshot(
            &self,
            output: &mut dyn std::io::Write,
        ) -> Result<usize, DspSnapshotError> {
            acacia_audio_effects::dsp::snapshot::write_value((*b"LCMP", self.snapshot()), output)
        }
    }

    test_access! {

        pub(crate) fn from_snapshot(
            bytes: &[u8],
            memory: &acacia_audio_core::AudioMemory,
        ) -> Result<Box<Self>, AudioError> {
            let saved = read_snapshot(bytes).map_err(|_| invalid())?;
            let preparation = saved.preparation;
            let mut restored = preparation.build(memory)?;
            let mut reader = Reader::from_bytes(saved.lines);
            for (index, destination) in restored.lines.iter_mut().enumerate() {
                if let Some(line) = read_line(&mut reader, preparation, index).map_err(|_| invalid())? {
                    let offset = index * restored.stride;
                    let delay = line.samples.len();
                    line.samples
                        .copy_to(&mut restored.memory[offset..offset + delay]);
                    *destination = DelayLine {
                        key: Some(line.key),
                        delay,
                        cursor: line.cursor,
                    };
                }
            }
            restored
                .restore_histories(saved.histories)
                .map_err(|_| invalid())?;
            saved.downstream.copy_to(&mut restored.downstream);
            saved.path.copy_to(&mut restored.path);
            restored.active = saved.active;
            restored.enabled = saved.enabled;
            restored.processed = saved.processed;
            restored.meter.value.store(saved.meter, Ordering::Release);
            Ok(restored)
        }
    }
}

fn read_snapshot(bytes: &[u8]) -> Result<BorrowedState<'_>, DspSnapshotError> {
    let mut reader = Reader::with_header(*b"LCMP", bytes)?;
    let preparation: CompensationPreparation = reader.read()?;
    preparation
        .validate()
        .map_err(|_| DspSnapshotError::InvalidState)?;
    let count = preparation.line_count();
    if reader.read::<usize>()? != count {
        return Err(DspSnapshotError::InvalidState);
    }
    let start = reader.remaining();
    for index in 0..count {
        read_line(&mut reader, preparation, index)?;
    }
    let lines = &start[..start.len() - reader.remaining().len()];
    let saved = State {
        preparation,
        lines,
        histories: super::detector_snapshot::validate(&mut reader, preparation)?,
        downstream: reader.sequence(MAX_BUSES, |_, _: usize| true)?,
        path: reader.sequence(MAX_BUSES, |_, _: usize| true)?,
        active: reader.read()?,
        enabled: reader.read()?,
        processed: reader.read()?,
        meter: reader.read()?,
    };
    reader.finish()?;
    let status = saved.meter >> 32;
    if status > LatencyCompensationState::FormatMismatch as u64
        || saved.active != (status == LatencyCompensationState::Active as u64)
        || saved.enabled == (status == LatencyCompensationState::Disabled as u64)
        || (!saved.processed && status > LatencyCompensationState::Pending as u64)
    {
        return Err(DspSnapshotError::InvalidState);
    }
    Ok(saved)
}

fn read_line<'a>(
    reader: &mut Reader<'a>,
    preparation: CompensationPreparation,
    index: usize,
) -> Result<Option<Line<Sequence<'a, f32>>>, DspSnapshotError> {
    if !reader.read::<bool>()? {
        return Ok(None);
    }
    let line = Line {
        key: reader.read::<RouteKey>()?,
        cursor: reader.read::<usize>()?,
        samples: reader.bounded_sequence(
            preparation.frames as usize * preparation.channels,
            |_, value: f32| value.is_finite(),
        )?,
    };
    if line.key.target as usize >= preparation.buses
        || line.key.tap > 2
        || (index >= preparation.voices * VOICE_ROUTES
            && (index
                < preparation.voices * VOICE_ROUTES + preparation.buses + preparation.send_slots
                || index
                    >= preparation.voices * VOICE_ROUTES
                        + preparation.buses
                        + preparation.send_slots
                        + preparation.voices * acacia_audio_effects::MAX_EFFECTS)
            && line.key.owner as usize >= preparation.buses)
        || !line.samples.len().is_multiple_of(preparation.channels)
        || !line.cursor.is_multiple_of(preparation.channels)
        || if line.samples.is_empty() {
            line.cursor != 0
        } else {
            line.cursor >= line.samples.len()
        }
    {
        return Err(DspSnapshotError::InvalidState);
    }
    Ok(Some(line))
}
test_access! {

fn invalid() -> AudioError {
    AudioError::InvalidParameter {
        name: "latency compensation snapshot",
        reason: "invalid delay buffer dimensions, routing state or playback history",
    }
}
}

#[cfg(test)]
#[path = "../../tests/mixer/compensation/snapshot.rs"]
mod tests;

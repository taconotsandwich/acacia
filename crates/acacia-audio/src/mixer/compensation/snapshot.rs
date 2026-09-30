use super::*;
use crate::DspSnapshotError;
use serde::{Deserialize, Serialize, Serializer, ser::SerializeSeq};

#[derive(Serialize, Deserialize)]
struct State<L, P> {
    preparation: CompensationPreparation,
    lines: L,
    downstream: P,
    path: P,
    active: bool,
    enabled: bool,
    processed: bool,
    meter: u64,
}

#[derive(Serialize, Deserialize)]
struct Line<M> {
    key: RouteKey,
    cursor: usize,
    samples: M,
}

struct Lines<'a>(&'a LatencyCompensation);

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
    fn snapshot(&self) -> State<Lines<'_>, &[usize]> {
        State {
            preparation: self.preparation(),
            lines: Lines(self),
            downstream: &self.downstream,
            path: &self.path,
            active: self.active,
            enabled: self.enabled,
            processed: self.processed,
            meter: self.meter.value.load(Ordering::Acquire),
        }
    }

    pub(crate) fn snapshot_size(&self) -> Result<usize, DspSnapshotError> {
        postcard::experimental::serialized_size(&(*b"LCMP", self.snapshot()))
            .map_err(|_| DspSnapshotError::InvalidState)
    }

    pub(crate) fn write_snapshot(
        &self,
        output: &mut dyn std::io::Write,
    ) -> Result<usize, DspSnapshotError> {
        crate::dsp::snapshot::write_value((*b"LCMP", self.snapshot()), output)
    }

    pub(crate) fn from_snapshot(bytes: &[u8]) -> Result<Box<Self>, AudioError> {
        type Saved = State<Vec<Option<Line<Vec<f32>>>>, Vec<usize>>;
        let ((magic, saved), remaining): (([u8; 4], Saved), _) =
            postcard::take_from_bytes(bytes).map_err(|_| invalid())?;
        if magic != *b"LCMP" || !remaining.is_empty() {
            return Err(invalid());
        }
        saved.preparation.validate()?;
        let preparation = saved.preparation;
        let voices = preparation.voices * VOICE_ROUTES;
        let lines = voices + preparation.buses + preparation.send_slots;
        let stride = preparation.frames as usize * preparation.channels;
        let status = saved.meter >> 32;
        if saved.lines.len() != lines
            || saved.downstream.len() != MAX_BUSES
            || saved.path.len() != MAX_BUSES
            || status > LatencyCompensationState::FormatMismatch as u64
            || saved.active != (status == LatencyCompensationState::Active as u64)
            || saved.enabled == (status == LatencyCompensationState::Disabled as u64)
            || (!saved.processed && status > LatencyCompensationState::Pending as u64)
            || saved.lines.iter().enumerate().any(|(index, line)| {
                line.as_ref().is_some_and(|line| {
                    line.key.target as usize >= preparation.buses
                        || line.key.tap > 2
                        || (index >= voices && line.key.owner as usize >= preparation.buses)
                        || line.samples.len() > stride
                        || !line.samples.len().is_multiple_of(preparation.channels)
                        || !line.cursor.is_multiple_of(preparation.channels)
                        || if line.samples.is_empty() {
                            line.cursor != 0
                        } else {
                            line.cursor >= line.samples.len()
                        }
                })
            })
        {
            return Err(invalid());
        }
        let mut restored = preparation.build()?;
        for (index, (destination, line)) in restored.lines.iter_mut().zip(saved.lines).enumerate() {
            if let Some(line) = line {
                let offset = index * stride;
                restored.memory[offset..offset + line.samples.len()].copy_from_slice(&line.samples);
                *destination = DelayLine {
                    key: Some(line.key),
                    delay: line.samples.len(),
                    cursor: line.cursor,
                };
            }
        }
        restored.downstream.copy_from_slice(&saved.downstream);
        restored.path.copy_from_slice(&saved.path);
        restored.active = saved.active;
        restored.enabled = saved.enabled;
        restored.processed = saved.processed;
        restored.meter.value.store(saved.meter, Ordering::Release);
        Ok(restored)
    }
}

fn invalid() -> AudioError {
    AudioError::InvalidParameter {
        name: "latency compensation snapshot",
        reason: "invalid delay buffer dimensions, routing state or playback history",
    }
}

#[cfg(test)]
#[path = "../../tests/mixer/compensation/snapshot.rs"]
mod tests;

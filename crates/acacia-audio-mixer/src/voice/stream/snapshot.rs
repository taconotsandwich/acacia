use super::*;
use acacia_audio_effects::DspSnapshotError;
use serde::{Deserialize, Serialize};
test_access! {

#[derive(Serialize, Deserialize)]
struct State<D> {
    sample_rate: u32,
    channels: u16,
    capacity: usize,
    generation: u64,
    consumed: [u8; 8],
    decoded: D,
    read_started: bool,
    input_ended: bool,
    underrun_phase: f64,
}
}
test_access! {


pub(crate) struct BorrowedStreamSnapshot<'a>(State<&'a [f32]>);
}

impl BorrowedStreamSnapshot<'_> {
    pub(crate) fn size(&self) -> Result<usize, DspSnapshotError> {
        postcard::experimental::serialized_size(&(*b"STRM", &self.0))
            .map_err(|_| DspSnapshotError::InvalidState)
    }

    pub(crate) fn write(&self, output: &mut dyn std::io::Write) -> Result<usize, DspSnapshotError> {
        acacia_audio_effects::dsp::snapshot::write_value((*b"STRM", &self.0), output)
    }
}

impl StreamingVoiceSource {
    test_access! {
        pub(crate) fn snapshot(&self) -> BorrowedStreamSnapshot<'_> {
            BorrowedStreamSnapshot(State {
                sample_rate: self.ring.sample_rate,
                channels: self.ring.channels,
                capacity: self.buffer.capacity_frames,
                generation: self.generation,
                consumed: self
                    .ring
                    .consumed_frames
                    .load(Ordering::Acquire)
                    .to_le_bytes(),
                decoded: self.resample_input(),
                read_started: self.read_started,
                input_ended: self.input_ended,
                underrun_phase: self.underrun_phase,
            })
        }
    }

    pub(crate) fn load_snapshot(&mut self, bytes: &[u8]) -> Result<(), DspSnapshotError> {
        let ((magic, saved), remaining): (([u8; 4], State<Vec<f32>>), _) =
            postcard::take_from_bytes(bytes).map_err(|_| DspSnapshotError::InvalidState)?;
        if magic != *b"STRM"
            || !remaining.is_empty()
            || !self.trace.as_ref().is_some_and(|trace| trace.is_replay())
            || saved.sample_rate != self.ring.sample_rate
            || saved.channels != self.ring.channels
            || saved.capacity != self.buffer.capacity_frames
            || saved.generation >= 1 << 62
            || saved.decoded.len() > self.decoded.len()
            || !saved
                .decoded
                .len()
                .is_multiple_of(usize::from(self.ring.channels))
            || !(0.0..1.0).contains(&saved.underrun_phase)
        {
            return Err(DspSnapshotError::InvalidState);
        }
        self.decoded[..saved.decoded.len()].copy_from_slice(&saved.decoded);
        self.generation = saved.generation;
        self.ring
            .consumed_frames
            .store(u64::from_le_bytes(saved.consumed), Ordering::Release);
        self.decoded_frames = saved.decoded.len() / usize::from(self.ring.channels);
        self.read_started = saved.read_started;
        self.input_ended = saved.input_ended;
        self.underrun_phase = saved.underrun_phase;
        Ok(())
    }
}

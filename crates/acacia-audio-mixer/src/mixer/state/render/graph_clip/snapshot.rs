use super::*;
use crate::processor_snapshot::BorrowedSnapshot;
use acacia_audio_effects::AudioProcessorSnapshotError;
use serde::{Deserialize, Serialize, Serializer, ser::SerializeSeq};

#[derive(Serialize, Deserialize)]
struct State<H, S> {
    sample_rate: u32,
    source_rate: u32,
    channels: u16,
    position: u64,
    phase: f64,
    history: H,
    source: Option<S>,
    playing: bool,
}

/// The bits of a history whose newest samples are still in the block's source.
struct HistoryBits<'a>([&'a [f32]; 2]);

impl Serialize for HistoryBits<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let [older, newer] = self.0;
        let mut sequence = serializer.serialize_seq(Some(older.len() + newer.len()))?;
        for sample in older.iter().chain(newer) {
            sequence.serialize_element(&sample.to_bits())?;
        }
        sequence.end()
    }
}

impl MixerGraphClip {
    /// The clip after the last frame it played, also in the middle of a block.
    fn snapshot(&self) -> Result<State<HistoryBits<'_>, BorrowedSnapshot<'_>>, AudioProcessorSnapshotError> {
        let (consumed, phase) = self.played_source_frames();
        let channels = usize::from(self.voice.clip_channels);
        let position = source::BufferPosition::of(&self.voice)
            .filter(|_| consumed != 0)
            .map_or(self.voice.playback_position, |position| {
                position.after(consumed) * channels as u64
            });
        Ok(State {
            sample_rate: self.sample_rate,
            source_rate: self.voice.clip_sample_rate,
            channels: self.voice.clip_channels,
            position,
            phase,
            history: HistoryBits(
                self.voice
                    .resample_history
                    .samples_after(&self.scratch.decoded, consumed, channels),
            ),
            source: match &self.voice.sample_source {
                VoiceSampleSource::Buffer(_) => None,
                VoiceSampleSource::Stream(stream) => Some(BorrowedSnapshot::stream(stream)?),
                _ => return Err(AudioProcessorSnapshotError::Unsupported),
            },
            playing: self.playing,
        })
    }

    pub fn snapshot_size(&self) -> Result<usize, AudioProcessorSnapshotError> {
        postcard::experimental::serialized_size(&(*b"GCLP", self.snapshot()?))
            .map_err(|_| AudioProcessorSnapshotError::InvalidState)
    }

    pub fn write_snapshot(&self, output: &mut dyn std::io::Write) -> Result<usize, AudioProcessorSnapshotError> {
        acacia_audio_effects::effects::snapshot::write_value((*b"GCLP", self.snapshot()?), output)
    }

    pub fn load_snapshot(&mut self, bytes: &[u8]) -> Result<(), AudioProcessorSnapshotError> {
        type Saved = ([u8; 4], State<Vec<u32>, Vec<u8>>);
        let ((magic, saved), remaining): (Saved, _) =
            postcard::take_from_bytes(bytes).map_err(|_| AudioProcessorSnapshotError::InvalidState)?;
        if magic != *b"GCLP"
            || !remaining.is_empty()
            || saved.sample_rate != self.sample_rate
            || saved.source_rate != self.voice.clip_sample_rate
            || saved.channels != self.voice.clip_channels
            || !saved.position.is_multiple_of(u64::from(saved.channels))
            || !saved.phase.is_finite()
            || saved.phase < 0.0
            || matches!(&self.voice.sample_source, VoiceSampleSource::Buffer(data) if saved.position > data.len() as u64)
        {
            return Err(AudioProcessorSnapshotError::InvalidState);
        }
        acacia_audio_core::resample::ResampleHistory::validate_recorded(&saved.history, saved.channels)
            .map_err(|_| AudioProcessorSnapshotError::InvalidState)?;
        match (&mut self.voice.sample_source, saved.source) {
            (VoiceSampleSource::Buffer(_), None) => {}
            (VoiceSampleSource::Stream(source), Some(history)) => source.load_snapshot(&history)?,
            _ => return Err(AudioProcessorSnapshotError::InvalidState),
        }
        self.voice
            .resample_history
            .restore_recorded(&saved.history, saved.channels)
            .map_err(|_| AudioProcessorSnapshotError::InvalidState)?;
        self.block = Block::default();
        self.voice.playback_position = saved.position;
        self.voice.resample_phase = saved.phase;
        self.playing = saved.playing;
        Ok(())
    }
}

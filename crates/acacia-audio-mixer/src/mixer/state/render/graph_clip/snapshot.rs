use super::*;
use crate::command_capture::processor_snapshot::BorrowedSnapshot;
use acacia_audio_capture_api::BorrowedSampleBits;
use acacia_audio_effects::DspSnapshotError;
use serde::{Deserialize, Serialize};
test_access! {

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
}

impl MixerGraphClip {
    test_access! {
        fn snapshot(
            &self,
        ) -> Result<State<BorrowedSampleBits<'_>, BorrowedSnapshot<'_>>, DspSnapshotError> {
            Ok(State {
                sample_rate: self.sample_rate,
                source_rate: self.voice.clip_sample_rate,
                channels: self.voice.clip_channels,
                position: self.voice.playback_position,
                phase: self.voice.resample_phase,
                history: BorrowedSampleBits(self.voice.resample_history.samples()),
                source: match &self.voice.sample_source {
                    VoiceSampleSource::Buffer(_) => None,
                    VoiceSampleSource::Stream(stream) => Some(BorrowedSnapshot::stream(stream)?),
                    _ => return Err(DspSnapshotError::Unsupported),
                },
                playing: self.playing,
            })
        }
    }

    pub(crate) fn snapshot_size(&self) -> Result<usize, DspSnapshotError> {
        postcard::experimental::serialized_size(&(*b"GCLP", self.snapshot()?))
            .map_err(|_| DspSnapshotError::InvalidState)
    }

    pub(crate) fn write_snapshot(
        &self,
        output: &mut dyn std::io::Write,
    ) -> Result<usize, DspSnapshotError> {
        acacia_audio_effects::dsp::snapshot::write_value((*b"GCLP", self.snapshot()?), output)
    }

    pub(crate) fn load_snapshot(&mut self, bytes: &[u8]) -> Result<(), DspSnapshotError> {
        type Saved = ([u8; 4], State<Vec<u32>, Vec<u8>>);
        let ((magic, saved), remaining): (Saved, _) =
            postcard::take_from_bytes(bytes).map_err(|_| DspSnapshotError::InvalidState)?;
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
            return Err(DspSnapshotError::InvalidState);
        }
        acacia_audio_core::resample::ResampleHistory::validate_recorded(
            &saved.history,
            saved.channels,
        )
        .map_err(|_| DspSnapshotError::InvalidState)?;
        match (&mut self.voice.sample_source, saved.source) {
            (VoiceSampleSource::Buffer(_), None) => {}
            (VoiceSampleSource::Stream(source), Some(history)) => source.load_snapshot(&history)?,
            _ => return Err(DspSnapshotError::InvalidState),
        }
        self.voice
            .resample_history
            .restore_recorded(&saved.history, saved.channels)
            .map_err(|_| DspSnapshotError::InvalidState)?;
        self.voice.playback_position = saved.position;
        self.voice.resample_phase = saved.phase;
        self.playing = saved.playing;
        Ok(())
    }
}

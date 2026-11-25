use super::*;

use acacia_audio_analysis::snapshot;
use acacia_audio_effects::DspSnapshotError;

use acacia_audio_core::Speaker;
use serde::{Deserialize, Serialize};
test_access! {

#[derive(Serialize, Deserialize)]
struct State<O = AudioCaptureOptions, S = Vec<Speaker>> {
    options: O,
    channels: usize,
    sample_rate: u32,
    speakers: Option<S>,
    dropped_frames: u64,
    paused: bool,
    stopped: bool,
    finished: bool,
}
}

impl CaptureTap {
    test_access! {
        fn definition(&self) -> (&AudioCaptureOptions, &acacia_audio_core::SpeakerLayout) {
            let RecordedAnalyzerDefinition::FileCapture {
                options, layout, ..
            } = self.recording.definition()
            else {
                unreachable!("file capture recipe");
            };
            (options, layout)
        }
    }

    test_access! {

        fn snapshot(&self) -> State<&AudioCaptureOptions, &[Speaker]> {
            let (options, layout) = self.definition();
            State {
                options,
                channels: self.channels,
                sample_rate: self.sample_rate,
                speakers: layout.speakers(),
                dropped_frames: self.shared.dropped_frames.load(Ordering::Relaxed),
                paused: self.shared.paused.load(Ordering::Acquire),
                stopped: self.shared.stop.load(Ordering::Acquire),
                finished: self.shared.finished.load(Ordering::Acquire),
            }
        }
    }

    pub(super) fn saved_size(&self) -> Result<usize, DspSnapshotError> {
        snapshot::size(self.name(), self.snapshot())
    }
    pub(super) fn write_saved(
        &self,
        output: &mut dyn std::io::Write,
    ) -> Result<usize, DspSnapshotError> {
        snapshot::write(self.name(), self.snapshot(), output)
    }
    pub(super) fn restore_saved(&mut self, input: &[u8]) -> Result<(), DspSnapshotError> {
        let state: State = snapshot::read(self.name(), input)?;
        let (options, layout) = self.definition();
        if &state.options != options
            || state.speakers.as_deref() != layout.speakers()
            || state.channels != self.channels
            || state.sample_rate != self.sample_rate
            || self.producer.slots() != self.producer.buffer().capacity()
        {
            return Err(DspSnapshotError::InvalidState);
        }
        // A replay exports only interval PCM; an earlier file's contents and
        // filesystem errors remain owned by its original writer.
        self.shared
            .dropped_frames
            .store(state.dropped_frames, Ordering::Relaxed);
        self.shared.paused.store(state.paused, Ordering::Release);
        self.shared.stop.store(state.stopped, Ordering::Release);
        self.shared
            .finished
            .store(state.finished, Ordering::Release);
        self.recording.used();
        Ok(())
    }
}

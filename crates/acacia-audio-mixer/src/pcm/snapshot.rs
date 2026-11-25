use super::*;

use crate::command_capture::RecordedAnalyzerDefinition;
use acacia_audio_analysis::snapshot;
use acacia_audio_effects::DspSnapshotError;

use acacia_audio_core::Speaker;
use serde::{Deserialize, Serialize};
test_access! {

#[derive(Serialize, Deserialize)]
enum Recipe<S = Vec<Speaker>> {
    Reader {
        format: AudioPcmFormat,
        options: AudioPcmOptions,
    },
    Recording {
        format: AudioPcmFormat,
        options: recording::AudioRecordingOptions,
        speakers: Option<S>,
    },
}
}

#[derive(Serialize, Deserialize)]
enum WriterState {
    Reader(crate::input::ring::PcmWriterCheckpoint),
    Recording(recording::Checkpoint),
}
test_access! {

#[derive(Serialize, Deserialize)]
struct State<R = Recipe> {
    recipe: R,
    writer: WriterState,
    next_sample: Option<u64>,
    source_frames: u64,
    reset: bool,
    closed: bool,
    finished: bool,
}
}

impl Recipe {
    fn matches(&self, definition: &RecordedAnalyzerDefinition) -> bool {
        match (self, definition) {
            (
                Self::Reader { format, options },
                RecordedAnalyzerDefinition::Pcm {
                    format: expected_format,
                    options: expected_options,
                },
            ) => format == expected_format && options == expected_options,
            (
                Self::Recording {
                    format,
                    options,
                    speakers,
                },
                RecordedAnalyzerDefinition::Recording {
                    format: expected_format,
                    options: expected_options,
                    layout,
                },
            ) => {
                format == expected_format
                    && options == expected_options
                    && speakers.as_deref() == layout.speakers()
            }
            _ => false,
        }
    }
}

impl Tap {
    test_access! {
        fn snapshot(&self) -> Result<State<Recipe<&[Speaker]>>, DspSnapshotError> {
            let recipe = match self.recording.definition() {
                RecordedAnalyzerDefinition::Pcm { format, options } => Recipe::Reader {
                    format: *format,
                    options: *options,
                },
                RecordedAnalyzerDefinition::Recording {
                    format,
                    options,
                    layout,
                } => Recipe::Recording {
                    format: *format,
                    options: *options,
                    speakers: layout.speakers(),
                },
                _ => return Err(DspSnapshotError::Unsupported),
            };
            Ok(State {
                recipe,
                writer: match &self.writer {
                    Sink::Reader(writer) => WriterState::Reader(writer.pcm_checkpoint()?),
                    Sink::Recording(writer) => WriterState::Recording(writer.checkpoint()),
                },
                next_sample: self.next_sample,
                source_frames: self.source_frames,
                reset: self.reset,
                closed: self.shared.closed(),
                finished: self.shared.finished(),
            })
        }
    }

    pub(super) fn saved_size(&self) -> Result<usize, DspSnapshotError> {
        snapshot::size(self.name(), self.snapshot()?)
    }
    pub(super) fn write_saved(
        &self,
        output: &mut dyn std::io::Write,
    ) -> Result<usize, DspSnapshotError> {
        snapshot::write(self.name(), self.snapshot()?, output)
    }
    pub(super) fn restore_saved(&mut self, input: &[u8]) -> Result<(), DspSnapshotError> {
        let state: State = snapshot::read(self.name(), input)?;
        if !state.recipe.matches(self.recording.definition()) {
            return Err(DspSnapshotError::InvalidState);
        }
        match (&mut self.writer, state.writer) {
            (Sink::Reader(writer), WriterState::Reader(state)) => {
                writer.restore_pcm_checkpoint(state)?
            }
            (Sink::Recording(writer), WriterState::Recording(saved)) => {
                writer.restore_checkpoint(saved, state.finished)?
            }
            _ => return Err(DspSnapshotError::InvalidState),
        }
        self.next_sample = state.next_sample;
        self.source_frames = state.source_frames;
        self.reset = state.reset;
        self.shared.closed.store(state.closed, Ordering::Release);
        self.shared
            .finished
            .store(state.finished, Ordering::Release);
        self.recording.used();
        Ok(())
    }
}

use crate::{AudioPcmFormat, AudioPcmOptions, recording::AudioRecordingOptions};
use acacia_audio_capture_api::AnalyzerRecording;
use acacia_audio_core::{AudioError, SpeakerLayout};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RecordedPcmDefinition {
    Recording {
        format: AudioPcmFormat,
        options: AudioRecordingOptions,
        layout: SpeakerLayout,
    },
    Pcm {
        format: AudioPcmFormat,
        options: AudioPcmOptions,
    },
}

impl RecordedPcmDefinition {
    pub fn validate(&self) -> Result<(), AudioError> {
        match self {
            Self::Recording {
                format,
                options,
                layout,
            } => crate::recording::validate(*format, *options, layout, options.max_frames as usize)
                .map(|_| ()),
            Self::Pcm { format, options } => options.validate(*format),
        }
    }
}

pub type PcmRecording = AnalyzerRecording<RecordedPcmDefinition>;

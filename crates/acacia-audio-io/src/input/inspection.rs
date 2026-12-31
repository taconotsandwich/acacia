use super::*;
use acacia_audio_core::AudioInputPermission;
use acacia_audio_mixer::{
    input::processing::AudioInputProcessingStatus, input::types::AudioInputDiagnostics, input::types::AudioInputFormat,
    input::types::AudioInputPosition,
};
use acacia_audio_voice::drift::AudioInputDriftStatus;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioInputInspection {
    pub permission: AudioInputPermission,
    pub error: Option<String>,
    pub sessions: Vec<AudioInputSessionInspection>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioInputSessionInspection {
    pub id: AudioInputSessionId,
    pub capturing: bool,
    pub suspended: bool,
    pub format: Option<AudioInputFormat>,
    pub available_frames: usize,
    pub position: AudioInputPosition,
    pub diagnostics: AudioInputDiagnostics,
    pub processing: Option<AudioInputProcessingStatus>,
    pub monitor_voice: Option<acacia_audio_core::AudioVoiceId>,
    pub monitor_drift: Option<AudioInputDriftStatus>,
    pub error: Option<String>,
}

impl AudioInput {}

pub trait AudioInputInternal: Sized {
    /// Copy tracked capture metadata without reading PCM, polling permission,
    /// consuming device notices or retaining the capture owner.
    fn inspect(&self) -> AudioInputInspection;
}

impl AudioInputInternal for AudioInput {
    /// Copy tracked capture metadata without reading PCM, polling permission,
    /// consuming device notices or retaining the capture owner.
    fn inspect(&self) -> AudioInputInspection {
        let sessions = self
            .sessions
            .iter()
            .filter_map(|(id, weak)| {
                let state = weak.upgrade()?;
                let state = state.lock().unwrap_or_else(PoisonError::into_inner);
                Some(AudioInputSessionInspection {
                    id: *id,
                    capturing: state.is_capturing(),
                    suspended: state.is_suspended(),
                    format: state.format(),
                    available_frames: state.available_frames(),
                    position: state.position(),
                    diagnostics: state.diagnostics(),
                    processing: state.processing_status(),
                    monitor_voice: state.monitor_voice(),
                    monitor_drift: state.monitor_drift(),
                    error: state.error().map(str::to_owned),
                })
            })
            .collect();
        AudioInputInspection {
            permission: self.permission(),
            error: self.permission_error().map(str::to_owned),
            sessions,
        }
    }
}

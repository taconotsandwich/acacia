use std::sync::Arc;

use crate::spatial::attenuation::AttenuationModel;
use crate::voice::source::VoiceSource;
use crate::voice::stream::StreamingVoiceConsumer;
use crate::{BusId, VoiceId};
use glam::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpatialParams {
    pub position: Vec3,
    pub velocity: Vec3,
    pub min_distance: f32,
    pub max_distance: f32,
    pub attenuation_model: AttenuationModel,
}

impl Default for SpatialParams {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            velocity: Vec3::ZERO,
            min_distance: 1.0,
            max_distance: 100.0,
            attenuation_model: AttenuationModel::InverseSquared,
        }
    }
}

#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum AudioCommand {
    PlayVoice {
        voice_id: VoiceId,
        source: VoiceSource,
        bus: BusId,
        priority: u8,
        clip_data: Arc<[f32]>,
        clip_sample_rate: u32,
        clip_channels: u16,
        start_frame: u64,
        fade_in_samples: u32,
        volume: f32,
        pitch: f32,
        pan: f32,
        looping: bool,
        spatial: Option<SpatialParams>,
    },
    PlayStream {
        voice_id: VoiceId,
        stream: StreamingVoiceConsumer,
        bus: BusId,
        priority: u8,
        fade_in_samples: u32,
        volume: f32,
        pitch: f32,
        pan: f32,
        spatial: Option<SpatialParams>,
    },
    StopVoice {
        voice_id: VoiceId,
        fade_ms: u32,
    },
    PauseVoice {
        voice_id: VoiceId,
    },
    ResumeVoice {
        voice_id: VoiceId,
    },
    SetVoiceVolume {
        voice_id: VoiceId,
        volume: f32,
        fade_ms: u32,
    },
    SetVoicePitch {
        voice_id: VoiceId,
        pitch: f32,
    },
    SetVoicePan {
        voice_id: VoiceId,
        pan: f32,
    },
    SetVoiceSpatial {
        voice_id: VoiceId,
        spatial: SpatialParams,
    },
    SetBusVolume {
        bus_id: BusId,
        volume: f32,
        fade_ms: u32,
    },
    SetBusMute {
        bus_id: BusId,
        muted: bool,
    },
    SetBusPause {
        bus_id: BusId,
        paused: bool,
    },
    SetListenerState {
        position: Vec3,
        forward: Vec3,
        up: Vec3,
        velocity: Vec3,
    },
    SetMasterVolume {
        volume: f32,
    },
    /// Speed of sound in m/s used by the doppler pitch calculation.
    SetSpeedOfSound {
        speed: f32,
    },
    SetDspClockPause {
        paused: bool,
    },
    /// Schedule a voice to begin playback at a specific DSP clock sample.
    PlayScheduled {
        voice_id: VoiceId,
        source: VoiceSource,
        bus: BusId,
        priority: u8,
        dsp_sample: u64,
        clip_data: Arc<[f32]>,
        clip_sample_rate: u32,
        clip_channels: u16,
        start_frame: u64,
        fade_in_samples: u32,
        volume: f32,
        pitch: f32,
        pan: f32,
        looping: bool,
        spatial: Option<SpatialParams>,
    },
}

#[cfg(test)]
#[path = "tests/command/mod.rs"]
mod tests;

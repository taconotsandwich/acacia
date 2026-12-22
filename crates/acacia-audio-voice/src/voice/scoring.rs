use crate::voice::source::AudioPlaybackState;
use acacia_audio_core::AudioBusId;
use acacia_audio_core::AudioVoiceId;
use acacia_audio_spatial::PreparedAttenuation;
use glam::Vec3;

#[derive(Debug, Clone)]
pub struct VirtualVoice {
    pub id: AudioVoiceId,
    pub position: Vec3,
    pub velocity: Vec3,
    pub volume: f32,
    pub playback_rate: f32,
    pub pan: f32,
    pub priority: u8,
    pub protected: bool,
    pub min_distance: f32,
    pub max_distance: f32,
    pub attenuation_model: PreparedAttenuation,
    pub state: AudioPlaybackState,
    pub bus: AudioBusId,
    pub playback_position: u64,
}

pub fn priority_score(priority: u8, audibility: f32) -> f32 {
    let score = audibility + (f32::from(priority) / 255.0) * 10.0;
    if score.is_nan() { f32::NEG_INFINITY } else { score }
}

#[cfg(test)]
#[path = "../tests/voice/scoring/mod.rs"]
mod tests;

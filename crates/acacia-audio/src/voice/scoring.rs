use crate::BusId;
use crate::VoiceId;
use crate::spatial::ListenerState;
use crate::spatial::attenuation::AttenuationModel;
use crate::voice::source::VoiceState;
use glam::Vec3;

#[derive(Debug, Clone)]
pub struct VirtualVoice {
    pub id: VoiceId,
    pub position: Vec3,
    pub velocity: Vec3,
    pub volume: f32,
    pub playback_rate: f32,
    pub pan: f32,
    pub priority: u8,
    pub min_distance: f32,
    pub max_distance: f32,
    pub attenuation_model: AttenuationModel,
    pub state: VoiceState,
    pub bus: BusId,
    pub playback_position: u64,
}

/// Compute a score for voice priority ranking.
/// Higher score = more important = should be physical.
pub fn compute_voice_score(voice: &VirtualVoice, listener: &ListenerState) -> f32 {
    let distance = (voice.position - listener.position).length();
    let attenuation =
        voice
            .attenuation_model
            .evaluate(distance, voice.min_distance, voice.max_distance);
    let audibility = voice.volume * attenuation;
    let priority_boost = (voice.priority as f32 / 255.0) * 10.0;
    audibility + priority_boost
}

#[cfg(test)]
#[path = "../tests/voice/scoring/mod.rs"]
mod tests;

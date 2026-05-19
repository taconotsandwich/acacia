use crate::spatial::attenuation::AttenuationModel;
use crate::spatial::ListenerState;
use crate::voice::source::VoiceState;
use crate::BusId;
use crate::VoiceId;
use glam::Vec3;

#[derive(Debug, Clone)]
pub struct VirtualVoice {
    pub id: VoiceId,
    pub position: Vec3,
    pub velocity: Vec3,
    pub volume: f32,
    pub pitch: f32,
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
mod tests {
    use super::*;

    fn make_voice(position: Vec3, volume: f32, priority: u8) -> VirtualVoice {
        VirtualVoice {
            id: VoiceId(0),
            position,
            velocity: Vec3::ZERO,
            volume,
            pitch: 1.0,
            pan: 0.0,
            priority,
            min_distance: 1.0,
            max_distance: 100.0,
            attenuation_model: AttenuationModel::InverseSquared,
            state: VoiceState::Playing,
            bus: BusId(1),
            playback_position: 0,
        }
    }

    fn default_listener() -> ListenerState {
        ListenerState::default()
    }

    #[test]
    fn score_at_origin_max_priority() {
        let voice = make_voice(Vec3::ZERO, 1.0, 255);
        let listener = default_listener();
        let score = compute_voice_score(&voice, &listener);
        // At distance ~0 (clamped to min=1.0), attenuation = 1.0, audibility = 1.0
        // priority_boost = 10.0
        assert!((score - 11.0).abs() < 0.1);
    }

    #[test]
    fn score_at_origin_zero_priority() {
        let voice = make_voice(Vec3::ZERO, 1.0, 0);
        let listener = default_listener();
        let score = compute_voice_score(&voice, &listener);
        // audibility = 1.0, priority_boost = 0.0
        assert!((score - 1.0).abs() < 0.1);
    }

    #[test]
    fn score_decreases_with_distance() {
        let near = make_voice(Vec3::new(2.0, 0.0, 0.0), 1.0, 128);
        let far = make_voice(Vec3::new(50.0, 0.0, 0.0), 1.0, 128);
        let listener = default_listener();
        let near_score = compute_voice_score(&near, &listener);
        let far_score = compute_voice_score(&far, &listener);
        assert!(near_score > far_score);
    }

    #[test]
    fn score_increases_with_volume() {
        let quiet = make_voice(Vec3::new(5.0, 0.0, 0.0), 0.1, 128);
        let loud = make_voice(Vec3::new(5.0, 0.0, 0.0), 1.0, 128);
        let listener = default_listener();
        assert!(compute_voice_score(&loud, &listener) > compute_voice_score(&quiet, &listener));
    }

    #[test]
    fn score_increases_with_priority() {
        let low = make_voice(Vec3::new(5.0, 0.0, 0.0), 1.0, 0);
        let high = make_voice(Vec3::new(5.0, 0.0, 0.0), 1.0, 255);
        let listener = default_listener();
        assert!(compute_voice_score(&high, &listener) > compute_voice_score(&low, &listener));
    }

    #[test]
    fn priority_boost_is_significant() {
        // High priority far away should beat low priority close
        let far_high = make_voice(Vec3::new(50.0, 0.0, 0.0), 1.0, 255);
        let near_low = make_voice(Vec3::new(2.0, 0.0, 0.0), 0.1, 0);
        let listener = default_listener();
        assert!(
            compute_voice_score(&far_high, &listener) > compute_voice_score(&near_low, &listener)
        );
    }
}

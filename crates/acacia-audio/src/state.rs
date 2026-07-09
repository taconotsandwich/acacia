use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::Entity;
use crossbeam_channel::Sender;
use glam::Vec3;

use crate::clock::DspClock;
use crate::command::AudioCommand;
use crate::voice::pool::VoicePool;
use crate::VoiceId;

/// Maximum per-frame position delta (in world units) treated as continuous
/// motion. Anything larger is a teleport: velocity is forced to zero and the
/// cached position is reset to the new spot.
pub const AUDIO_TELEPORT_THRESHOLD: f32 = 100.0;

/// Smallest delta-time (seconds) for which a velocity is computed. Below this
/// the divide is unstable, so velocity is treated as zero.
pub const AUDIO_MIN_VELOCITY_DT: f32 = 1e-6;

/// A main-thread-readable handle to the DSP sample clock that the audio output
/// thread advances. This is the master clock for A/V sync. Present even in
/// no-output mode (advanced manually by tests).
pub struct AudioClock(pub Arc<DspClock>);

impl acacia_ecs::Resource for AudioClock {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AudioSourceDomain {
    Source3D,
    Source2D,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AudioSourceKey {
    pub entity: Entity,
    pub domain: AudioSourceDomain,
}

pub struct AudioState {
    pub command_tx: Sender<AudioCommand>,
    pub voice_pool: VoicePool,
    /// Maps source components with active voices to their playing voice IDs.
    /// Used by cleanup to stop voices when entities despawn or sources are removed.
    pub tracked_audio_sources: HashMap<AudioSourceKey, Vec<VoiceId>>,
}

impl acacia_ecs::Resource for AudioState {}

/// Tracks the previous world position of each spatial audio emitter and of the
/// active listener so the spatial-update systems can derive a velocity from the
/// per-frame delta for the doppler pitch shift.
#[derive(Debug, Default)]
pub struct AudioSourceVelocityCache {
    pub positions: HashMap<Entity, Vec3>,
    pub listener_position: Option<Vec3>,
}

impl acacia_ecs::Resource for AudioSourceVelocityCache {}

/// Compute a velocity from a previous and current position over `dt` seconds,
/// applying the shared first-frame, teleport, and tiny-dt guards. Returns the
/// velocity and the position to store back as the new previous position.
///
/// - No previous observation -> zero velocity (first frame).
/// - `dt <= AUDIO_MIN_VELOCITY_DT` -> zero velocity (unstable divide).
/// - Delta magnitude > `AUDIO_TELEPORT_THRESHOLD` -> zero velocity (teleport);
///   the cache is reset to the new position.
pub fn velocity_from_delta(prev: Option<Vec3>, current: Vec3, dt: f32) -> Vec3 {
    let Some(prev) = prev else {
        return Vec3::ZERO;
    };
    if dt <= AUDIO_MIN_VELOCITY_DT {
        return Vec3::ZERO;
    }
    let delta = current - prev;
    if delta.length() > AUDIO_TELEPORT_THRESHOLD {
        return Vec3::ZERO;
    }
    delta / dt
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_state_construction() {
        let (tx, _rx) = crossbeam_channel::unbounded();
        let state = AudioState {
            command_tx: tx,
            voice_pool: VoicePool::new(64),
            tracked_audio_sources: HashMap::new(),
        };
        assert_eq!(state.voice_pool.virtual_count(), 0);
        assert!(state.tracked_audio_sources.is_empty());
    }

    #[test]
    fn velocity_first_observation_is_zero() {
        let v = velocity_from_delta(None, Vec3::new(5.0, 0.0, 0.0), 0.1);
        assert_eq!(v, Vec3::ZERO);
    }

    #[test]
    fn velocity_from_continuous_motion_is_nonzero() {
        let v = velocity_from_delta(Some(Vec3::ZERO), Vec3::new(2.0, 0.0, 0.0), 0.5);
        assert_eq!(v, Vec3::new(4.0, 0.0, 0.0));
    }

    #[test]
    fn velocity_teleport_is_zero() {
        let v = velocity_from_delta(Some(Vec3::ZERO), Vec3::new(150.0, 0.0, 0.0), 0.1);
        assert_eq!(v, Vec3::ZERO);
    }

    #[test]
    fn velocity_tiny_dt_is_zero() {
        let v = velocity_from_delta(Some(Vec3::ZERO), Vec3::new(1.0, 0.0, 0.0), 0.0);
        assert_eq!(v, Vec3::ZERO);
    }
}

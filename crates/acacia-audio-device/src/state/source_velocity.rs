use super::*;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[derive(Debug, Clone, PartialEq)]
pub struct CachedVoiceUpdate {
    pub source_rotation: glam::Quat,
    pub listeners: acacia_audio_spatial::spatial::listeners::AudioListenerSelection,
    pub volume: f32,
    pub playback_rate: f32,
    pub pan: f32,
    pub spatial: Option<PreparedSpatialParams>,
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CachedAttachedPose {
    pub key: AudioSourceKey,
    pub position: Vec3,
    pub rotation: glam::Quat,
}

#[derive(Debug, Default)]
pub struct AudioSourceVelocityCache {
    pub positions: HashMap<Entity, Vec3>,
    #[cfg(feature = "test-support")]
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    pub voice_updates: HashMap<AudioVoiceId, CachedVoiceUpdate>,
    #[cfg(not(feature = "test-support"))]
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    pub(crate) voice_updates: HashMap<AudioVoiceId, CachedVoiceUpdate>,
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    pub(crate) attached_poses: HashMap<AudioVoiceId, CachedAttachedPose>,
}

impl acacia_ecs::Resource for AudioSourceVelocityCache {}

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

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub trait AudioSourceVelocityCacheAccessInternal {
    fn voice_updates_internal(&mut self) -> &mut HashMap<AudioVoiceId, CachedVoiceUpdate>;
    fn attached_poses_internal(&mut self) -> &mut HashMap<AudioVoiceId, CachedAttachedPose>;
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
impl AudioSourceVelocityCacheAccessInternal for AudioSourceVelocityCache {
    fn voice_updates_internal(&mut self) -> &mut HashMap<AudioVoiceId, CachedVoiceUpdate> {
        &mut self.voice_updates
    }

    fn attached_poses_internal(&mut self) -> &mut HashMap<AudioVoiceId, CachedAttachedPose> {
        &mut self.attached_poses
    }
}

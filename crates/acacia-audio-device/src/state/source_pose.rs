use super::{AudioSourceDomain, AudioState};
use glam::{Quat, Vec3};

#[derive(Clone, Copy)]
pub struct SourcePose {
    pub(crate) position: Vec3,
    pub rotation: Quat,
}

impl SourcePose {
    pub fn forward(self, domain: AudioSourceDomain) -> Vec3 {
        self.rotation
            * match domain {
                AudioSourceDomain::Source3D => Vec3::Z,
                AudioSourceDomain::Source2D => Vec3::Y,
            }
    }
}

impl AudioState {}

pub trait AudioStateInternal: Sized {
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    fn observe_source_pose(
        &mut self,
        key: super::AudioSourceKey,
        position: Vec3,
        rotation: Quat,
    ) -> Result<(), acacia_audio_core::AudioError>;
}

impl AudioStateInternal for AudioState {
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    fn observe_source_pose(
        &mut self,
        key: super::AudioSourceKey,
        position: Vec3,
        rotation: Quat,
    ) -> Result<(), acacia_audio_core::AudioError> {
        if !position.is_finite() {
            return Err(acacia_audio_core::channels::invalid(
                "source position must be finite",
            ));
        }
        let rotation = acacia_audio_core::channels::ambisonics::normalize_rotation(rotation)?;
        let pose = SourcePose { position, rotation };
        if let Some(stored) = self.source_poses.get_mut(&key) {
            *stored = pose;
        } else {
            let memory = self.memory();
            self.source_poses
                .prepare_insert(&key, &memory)?
                .commit(std::iter::once((key, pose)));
        }
        Ok(())
    }
}

pub trait AudioStateSourcePoseAccessInternal {
    fn source_pose_internal(&self, key: super::AudioSourceKey) -> Option<SourcePose>;
    fn retain_source_poses_internal(&mut self, alive: impl FnMut(&super::AudioSourceKey) -> bool);
}
impl AudioStateSourcePoseAccessInternal for AudioState {
    fn source_pose_internal(&self, key: super::AudioSourceKey) -> Option<SourcePose> {
        self.source_poses.get(&key).copied()
    }
    fn retain_source_poses_internal(
        &mut self,
        mut alive: impl FnMut(&super::AudioSourceKey) -> bool,
    ) {
        self.source_poses.retain(|key, _| alive(key));
    }
}

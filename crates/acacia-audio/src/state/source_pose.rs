use super::{AudioSourceDomain, AudioState};
use glam::{Quat, Vec3};

#[derive(Clone, Copy)]
pub(crate) struct SourcePose {
    pub(crate) position: Vec3,
    pub(crate) rotation: Quat,
}

impl SourcePose {
    pub(crate) fn forward(self, domain: AudioSourceDomain) -> Vec3 {
        self.rotation
            * match domain {
                AudioSourceDomain::Source3D => Vec3::Z,
                AudioSourceDomain::Source2D => Vec3::Y,
            }
    }
}

impl AudioState {
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    pub(crate) fn observe_source_pose(
        &mut self,
        key: super::AudioSourceKey,
        position: Vec3,
        rotation: Quat,
    ) -> Result<(), crate::AudioError> {
        if !position.is_finite() {
            return Err(crate::channels::invalid("source position must be finite"));
        }
        let rotation = crate::channels::ambisonics::normalize_rotation(rotation)?;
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

use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::spatial::paths::VoicePaths;
use crate::{AttenuationModel, AudioError, AudioMemory, PreparedAttenuation, VoiceId};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpatialParams<A = AttenuationModel> {
    pub position: Vec3,
    pub velocity: Vec3,
    pub min_distance: f32,
    pub max_distance: f32,
    pub attenuation_model: A,
    #[serde(default)]
    pub cone: Option<crate::spatial::cone::DirectionalCone>,
    #[serde(default)]
    pub occlusion: crate::spatial::occlusion::OcclusionParams,
}

pub type PreparedSpatialParams = SpatialParams<PreparedAttenuation>;

impl<A: Default> Default for SpatialParams<A> {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            velocity: Vec3::ZERO,
            min_distance: 1.0,
            max_distance: 100.0,
            attenuation_model: A::default(),
            cone: None,
            occlusion: Default::default(),
        }
    }
}

impl SpatialParams {
    pub fn prepare(self, memory: &AudioMemory) -> Result<PreparedSpatialParams, AudioError> {
        Ok(SpatialParams {
            position: self.position,
            velocity: self.velocity,
            min_distance: self.min_distance,
            max_distance: self.max_distance,
            attenuation_model: PreparedAttenuation::new(self.attenuation_model, memory)?,
            cone: self.cone,
            occlusion: self.occlusion,
        })
    }
}

#[derive(Debug)]
pub enum SpatialCommand {
    /// Replace what the room graph found for one voice.
    SetVoicePaths {
        voice_id: VoiceId,
        paths: VoicePaths,
    },
}

impl SpatialCommand {
    pub(super) fn route_delivery(
        &mut self,
        _queue: crate::voice::monitor::delivery::DeliveryQueue,
    ) {
    }

    pub(super) fn report_retired(&self, _state: crate::PlaybackState, _sample: u64) {}
}

use super::{
    ListenerState,
    hrtf::{self, HrtfSpatializer, Spatializer},
    occlusion::OcclusionFilter,
};
use crate::{SpatialParams, VoiceId};
use glam::Vec3;

#[derive(Debug)]
pub(crate) struct SpatialVoiceState {
    pub voice: Option<VoiceId>,
    pub renderer: Box<dyn HrtfSpatializer>,
    pub filter: OcclusionFilter,
    pub tail_remaining: usize,
}

impl SpatialVoiceState {
    pub fn new(kind: Spatializer, rate: u32) -> Self {
        Self {
            voice: None,
            renderer: hrtf::build(kind, rate),
            filter: OcclusionFilter::default(),
            tail_remaining: 0,
        }
    }
    pub fn reset(&mut self) {
        self.voice = None;
        self.renderer.reset();
        self.filter.reset();
        self.tail_remaining = 0;
    }
    pub fn bind(&mut self, voice: VoiceId) {
        if self.voice != Some(voice) {
            self.reset();
            self.voice = Some(voice);
        }
    }
    pub fn configure(
        &mut self,
        spatial: &SpatialParams,
        listener: &ListenerState,
        rate: u32,
        renderer: Option<&mut Box<dyn HrtfSpatializer>>,
    ) {
        let direction = (spatial.position - listener.position).normalize_or_zero();
        let forward = listener.forward.try_normalize().unwrap_or(Vec3::Z);
        let right = forward
            .cross(listener.up)
            .try_normalize()
            .unwrap_or(Vec3::NEG_X);
        let up = right.cross(forward).normalize_or_zero();
        let azimuth = direction.dot(right).atan2(direction.dot(forward));
        let elevation = direction.dot(up).clamp(-1.0, 1.0).asin();
        renderer
            .unwrap_or(&mut self.renderer)
            .set_direction(azimuth, elevation);
        self.filter.configure(spatial.occlusion, rate);
    }
}

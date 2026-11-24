use super::*;
use crate::RecordedSpatializers;
use crate::command_capture::{
    processor_snapshot::BorrowedSnapshot, spatializers::BorrowedSpatializers,
};
use acacia_audio_spatial::spatial::occlusion::RecordedOcclusionFilter;

use acacia_audio_core::AudioError;
use acacia_audio_spatial::PreparedSpatializersInternal;
use acacia_audio_spatial::RecordedOcclusionFilterInternal;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedSpatialListener<H = Vec<f32>> {
    pub filter: RecordedOcclusionFilter<H>,
    pub path_filter: RecordedOcclusionFilter<H>,
    pub path_enabled: bool,
    pub direction: glam::Vec3,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedSpatialVoice<R = [Vec<u8>; MAX_LISTENERS], H = Vec<f32>> {
    pub voice: VoiceId,
    pub renderers: RecordedSpatializers<R>,
    pub listeners: [RecordedSpatialListener<H>; MAX_LISTENERS],
}

impl SpatialVoiceState {
    pub(crate) fn recorded(
        &self,
        sample_rate: u32,
    ) -> Option<RecordedSpatialVoice<[BorrowedSnapshot<'_>; MAX_LISTENERS], &[f32]>> {
        Some(RecordedSpatialVoice {
            voice: self.voice?,
            renderers: BorrowedSpatializers::capture_renderers(self.kind, sample_rate, |index| {
                self.listeners[index].renderer.as_ref()
            })?,
            listeners: std::array::from_fn(|index| {
                let listener = &self.listeners[index];
                RecordedSpatialListener {
                    filter: listener.filter.recorded(),
                    path_filter: listener.path_filter.recorded(),
                    path_enabled: listener.path_enabled,
                    direction: listener.direction,
                    active: listener.active,
                }
            }),
        })
    }
}

impl RecordedSpatialVoice {
    pub(crate) fn prepare(
        self,
        kind: Spatializer,
        rate: u32,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<SpatialVoiceState, AudioError> {
        if self.renderers.kind != kind || self.renderers.sample_rate != rate {
            return Err(invalid());
        }
        let renderers = self.renderers.prepare(memory)?.into_renderers();
        let mut listeners = std::array::from_fn::<_, MAX_LISTENERS, _>(|_| None);
        let mut destinations = listeners.iter_mut();
        for (saved, renderer) in self.listeners.into_iter().zip(renderers) {
            if !saved.direction.is_finite() || (saved.direction.length_squared() - 1.0).abs() > 1e-5
            {
                return Err(invalid());
            }
            *destinations.next().expect("eight listener slots") = Some(SpatialListenerState {
                renderer,
                filter: saved.filter.prepare()?,
                path_filter: saved.path_filter.prepare()?,
                path_enabled: saved.path_enabled,
                direction: saved.direction,
                active: saved.active,
            });
        }
        Ok(SpatialVoiceState {
            voice: Some(self.voice),
            kind,
            listeners: listeners.map(|listener| listener.expect("eight restored listeners")),
        })
    }
}
test_access! {

fn invalid() -> AudioError {
    AudioError::InvalidParameter {
        name: "recorded spatial voice",
        reason: "invalid renderer format or listener direction",
    }
}
}

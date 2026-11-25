use crate::RecordedSpatializers;
use crate::spatializers::BorrowedSpatializers;
use acacia_audio_core::{AudioError, VoiceId};
use acacia_audio_mixer::processor_snapshot::BorrowedSnapshot;
use acacia_audio_mixer::spatial::voice::{SpatialListenerState, SpatialVoiceState};
use acacia_audio_spatial::PreparedSpatializersInternal;
use acacia_audio_spatial::RecordedOcclusionFilterInternal;
use acacia_audio_spatial::spatial::hrtf::Spatializer;
use acacia_audio_spatial::spatial::listeners::MAX_LISTENERS;
use acacia_audio_spatial::spatial::occlusion::RecordedOcclusionFilter;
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

pub(crate) type BorrowedSpatialVoice<'a> =
    RecordedSpatialVoice<[BorrowedSnapshot<'a>; MAX_LISTENERS], &'a [f32]>;

impl<'a> BorrowedSpatialVoice<'a> {
    pub(crate) fn capture(voice: &'a SpatialVoiceState, sample_rate: u32) -> Option<Self> {
        Some(RecordedSpatialVoice {
            voice: voice.voice?,
            renderers: BorrowedSpatializers::capture_renderers(voice.kind, sample_rate, |index| {
                voice.listeners[index].renderer.as_ref()
            })?,
            listeners: std::array::from_fn(|index| {
                let listener = &voice.listeners[index];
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

#[cfg(test)]
#[path = "tests/spatial_memory.rs"]
mod tests;

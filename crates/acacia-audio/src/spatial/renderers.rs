use super::{hrtf::HrtfSpatializer, listeners::MAX_LISTENERS};
use crate::AudioError;

/// Independent spatializer histories for the eight listener slots, prepared
/// on the control thread and reclaimed with the voice away from rendering.
#[derive(Debug)]
pub struct PreparedSpatializers {
    renderers: [Box<dyn HrtfSpatializer>; MAX_LISTENERS],
    pub(crate) builtin: Option<super::hrtf::Spatializer>,
    pub(crate) sample_rate: Option<u32>,
}

impl PreparedSpatializers {
    pub fn new(
        mut factory: impl FnMut() -> Result<Box<dyn HrtfSpatializer>, AudioError>,
    ) -> Result<Self, AudioError> {
        let mut renderers: Vec<Box<dyn HrtfSpatializer>> = Vec::with_capacity(MAX_LISTENERS);
        for _ in 0..MAX_LISTENERS {
            let renderer = factory()?;
            if renderers
                .first()
                .is_some_and(|first| first.latency_frames() != renderer.latency_frames())
            {
                return Err(AudioError::InvalidParameter {
                    name: "spatializer",
                    reason: "instances of one spatializer must have the same processing latency",
                });
            }
            renderers.push(renderer);
        }
        Ok(Self {
            renderers: renderers.try_into().expect("eight prepared spatializers"),
            builtin: None,
            sample_rate: None,
        })
    }

    pub fn latency_frames(&self) -> usize {
        self.renderers[0].latency_frames()
    }

    pub(crate) fn into_renderers(self) -> [Box<dyn HrtfSpatializer>; MAX_LISTENERS] {
        self.renderers
    }

    pub(crate) fn renderer(&self, index: usize) -> &dyn HrtfSpatializer {
        self.renderers[index].as_ref()
    }

    pub(crate) fn renderer_mut(&mut self, index: usize) -> &mut dyn HrtfSpatializer {
        self.renderers[index].as_mut()
    }

    pub(crate) fn reset(&mut self) {
        for renderer in &mut self.renderers {
            renderer.reset();
        }
    }
}

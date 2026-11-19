use super::{hrtf::HrtfSpatializer, listeners::MAX_LISTENERS};
use crate::{AudioError, AudioMemory, AudioMemoryCategory, memory::MemoryReservation};

/// Independent spatializer histories for the eight listener slots, prepared
/// on the control thread and reclaimed with the voice away from rendering.
#[derive(Debug)]
pub struct PreparedSpatializers {
    renderers: [Box<dyn HrtfSpatializer>; MAX_LISTENERS],
    pub(crate) builtin: Option<super::hrtf::Spatializer>,
    pub(crate) sample_rate: Option<u32>,
    _storage: MemoryReservation,
}

impl PreparedSpatializers {
    pub fn new(
        factory: impl FnMut() -> Result<Box<dyn HrtfSpatializer>, AudioError>,
        memory: &AudioMemory,
    ) -> Result<Box<Self>, AudioError> {
        let storage = memory.reserve(AudioMemoryCategory::Dsp, size_of::<Self>() as u64)?;
        Ok(Box::new(Self {
            renderers: prepare_renderers(factory)?,
            builtin: None,
            sample_rate: None,
            _storage: storage,
        }))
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

pub(crate) fn prepare_renderers(
    mut factory: impl FnMut() -> Result<Box<dyn HrtfSpatializer>, AudioError>,
) -> Result<[Box<dyn HrtfSpatializer>; MAX_LISTENERS], AudioError> {
    let mut renderers: [Option<Box<dyn HrtfSpatializer>>; MAX_LISTENERS] =
        std::array::from_fn(|_| None);
    let mut latency = None;
    for destination in &mut renderers {
        let renderer = factory()?;
        if latency.is_some_and(|latency| latency != renderer.latency_frames()) {
            return Err(AudioError::InvalidParameter {
                name: "spatializer",
                reason: "instances of one spatializer must have the same processing latency",
            });
        }
        latency = Some(renderer.latency_frames());
        *destination = Some(renderer);
    }
    Ok(renderers.map(|renderer| renderer.expect("prepared every listener")))
}

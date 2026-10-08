use super::{processor_snapshot::BorrowedSnapshot, replay::invalid};
use crate::{
    AudioError, MAX_LISTENERS, PreparedSpatializers,
    spatial::hrtf::{self, Spatializer},
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedSpatializers<S = [Vec<u8>; MAX_LISTENERS]> {
    pub kind: Spatializer,
    pub sample_rate: u32,
    pub renderers: S,
}

pub(crate) type BorrowedSpatializers<'a> =
    RecordedSpatializers<[BorrowedSnapshot<'a>; MAX_LISTENERS]>;

impl<'a> BorrowedSpatializers<'a> {
    pub(super) fn capture(prepared: &'a PreparedSpatializers) -> Option<Self> {
        let kind = prepared.builtin?;
        let sample_rate = prepared.sample_rate?;
        Self::capture_renderers(kind, sample_rate, |index| prepared.renderer(index))
    }

    pub(crate) fn capture_renderers(
        kind: Spatializer,
        sample_rate: u32,
        renderer: impl Fn(usize) -> &'a dyn crate::HrtfSpatializer,
    ) -> Option<Self> {
        let mut renderers = std::array::from_fn(|_| None);
        for (index, saved) in renderers.iter_mut().enumerate() {
            *saved = Some(BorrowedSnapshot::spatializer(renderer(index)).ok()?);
        }
        Some(Self {
            kind,
            sample_rate,
            renderers: renderers.map(|renderer| renderer.expect("captured renderer")),
        })
    }
}

impl RecordedSpatializers {
    pub(crate) fn validate(&self) -> Result<(), AudioError> {
        if self.sample_rate == 0
            || self.sample_rate > 384000
            || (self.kind == Spatializer::Hrtf
                && (!cfg!(feature = "hrtf") || !(8000..=192000).contains(&self.sample_rate)))
            || self.renderers.iter().any(Vec::is_empty)
        {
            return Err(invalid("invalid recorded spatializer preparation"));
        }
        Ok(())
    }

    pub(crate) fn prepare(
        self,
        memory: &crate::AudioMemory,
    ) -> Result<Box<PreparedSpatializers>, AudioError> {
        self.validate()?;
        let mut prepared =
            PreparedSpatializers::new(|| hrtf::build(self.kind, self.sample_rate, memory), memory)?;
        prepared.builtin = Some(self.kind);
        prepared.sample_rate = Some(self.sample_rate);
        for (index, saved) in self.renderers.iter().enumerate() {
            prepared
                .renderer_mut(index)
                .restore_snapshot(saved)
                .map_err(|_| invalid("invalid recorded spatializer history"))?;
        }
        Ok(prepared)
    }
}

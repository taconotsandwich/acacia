use super::replay::invalid;
use acacia_audio_core::AudioError;
use acacia_audio_mixer::processor_snapshot::BorrowedSnapshot;
use acacia_audio_spatial::MAX_LISTENERS;
use acacia_audio_spatial::PreparedSpatializers;
use acacia_audio_spatial::PreparedSpatializersInternal;
use acacia_audio_spatial::spatial::hrtf;
use acacia_audio_spatial::spatial::hrtf::Spatializer;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedSpatializers<S = [Vec<u8>; MAX_LISTENERS]> {
    pub kind: Spatializer,
    pub sample_rate: u32,
    pub renderers: S,
}
test_access! {

pub(crate) type BorrowedSpatializers<'a> =
    RecordedSpatializers<[BorrowedSnapshot<'a>; MAX_LISTENERS]>;
}

impl<'a> BorrowedSpatializers<'a> {
    test_access! {
        pub(super) fn capture(prepared: &'a PreparedSpatializers) -> Option<Self> {
            let kind = prepared.builtin()?;
            let sample_rate = prepared.sample_rate()?;
            Self::capture_renderers(kind, sample_rate, |index| prepared.renderer(index))
        }
    }

    pub(crate) fn capture_renderers(
        kind: Spatializer,
        sample_rate: u32,
        renderer: impl Fn(usize) -> &'a dyn acacia_audio_spatial::HrtfSpatializer,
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
    test_access! {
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
    }

    test_access! {

        pub(crate) fn prepare(
            self,
            memory: &acacia_audio_core::AudioMemory,
        ) -> Result<Box<PreparedSpatializers>, AudioError> {
            self.validate()?;
            let mut prepared =
                PreparedSpatializers::new(|| hrtf::build(self.kind, self.sample_rate, memory), memory)?;
            prepared.set_builtin(Some(self.kind), self.sample_rate);
            for (index, saved) in self.renderers.iter().enumerate() {
                prepared
                    .renderer_mut(index)
                    .restore_snapshot(saved)
                    .map_err(|_| invalid("invalid recorded spatializer history"))?;
            }
            Ok(prepared)
        }
    }
}

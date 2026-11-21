use crate::{DspClock, state::command_sink::CommandSink};

use std::sync::Arc;
pub trait ScheduleHost {
    fn clock_handle(&self) -> Arc<DspClock>;
    fn command_sink(&self) -> CommandSink;
    fn schedule_generation(&self) -> u64;
}

pub trait SpatializerInsertion {
    fn commit(self, entries: &[(crate::AudioProcessorId, crate::AudioProcessor)]);
}
pub trait SpatializerHost {
    type Insertion<'a>: SpatializerInsertion
    where
        Self: 'a;
    fn memory(&self) -> acacia_audio_core::AudioMemory;
    fn validate_native_spatializer_name(
        &self,
        name: &str,
    ) -> Result<(), acacia_audio_core::AudioError>;
    fn prepare_native_spatializers(
        &mut self,
        count: usize,
    ) -> Result<Self::Insertion<'_>, acacia_audio_core::AudioError>;
    fn has_native_spatializer(&self, id: crate::AudioProcessorId, name: &str) -> bool;
    fn remove_native_spatializer(&mut self, id: crate::AudioProcessorId, name: &str);
}

pub mod host;
pub use host::{ControlHost, RuntimeHost};

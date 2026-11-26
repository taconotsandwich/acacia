use crate::clock::{DspClock, deadline::DeadlineUpdate};

use std::sync::Arc;

pub trait DeadlineSink: Send + Sync {
    fn memory(&self) -> &acacia_audio_core::AudioMemory;

    fn publish_deadline_update(
        &self,
        update: DeadlineUpdate,
    ) -> Result<(), acacia_audio_core::AudioError>;
}

pub trait ScheduleHost {
    fn clock_handle(&self) -> Arc<DspClock>;
    fn deadline_sink(&self) -> Arc<dyn DeadlineSink>;
    fn schedule_generation(&self) -> u64;
}

pub trait SpatializerInsertion<Id, Processor> {
    fn commit(self, entries: &[(Id, Processor)]);
}

pub trait SpatializerHost<Id, Processor> {
    type Insertion<'a>: SpatializerInsertion<Id, Processor>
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
    fn has_native_spatializer(&self, id: Id, name: &str) -> bool;
    fn remove_native_spatializer(&mut self, id: Id, name: &str);
}

pub mod host;
pub use host::{ControlHost, NoState};

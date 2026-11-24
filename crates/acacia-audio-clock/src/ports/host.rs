use super::*;

pub trait ControlHost:
    Clone
    + Copy
    + Default
    + std::fmt::Debug
    + PartialEq
    + Eq
    + Send
    + Sync
    + std::panic::UnwindSafe
    + std::panic::RefUnwindSafe
    + 'static
{
    type State: ScheduleHost;
}

pub enum NoState {}

impl ScheduleHost for NoState {
    fn clock_handle(&self) -> Arc<DspClock> {
        match *self {}
    }

    fn deadline_sink(&self) -> Arc<dyn DeadlineSink> {
        match *self {}
    }

    fn schedule_generation(&self) -> u64 {
        match *self {}
    }
}

impl SpatializerInsertion<(), ()> for NoState {
    fn commit(self, _: &[((), ())]) {
        match self {}
    }
}

impl SpatializerHost<(), ()> for NoState {
    type Insertion<'a> = Self;

    fn memory(&self) -> acacia_audio_core::AudioMemory {
        match *self {}
    }

    fn validate_native_spatializer_name(
        &self,
        _: &str,
    ) -> Result<(), acacia_audio_core::AudioError> {
        match *self {}
    }

    fn prepare_native_spatializers(
        &mut self,
        _: usize,
    ) -> Result<Self::Insertion<'_>, acacia_audio_core::AudioError> {
        match *self {}
    }

    fn has_native_spatializer(&self, _: (), _: &str) -> bool {
        match *self {}
    }

    fn remove_native_spatializer(&mut self, _: (), _: &str) {
        match *self {}
    }
}

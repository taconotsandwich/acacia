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
    type State: ScheduleHost + SpatializerHost;
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RuntimeHost;
pub enum NoState {}
impl ControlHost for RuntimeHost {
    type State = NoState;
}
impl ScheduleHost for NoState {
    fn clock_handle(&self) -> Arc<DspClock> {
        match *self {}
    }
    fn command_sink(&self) -> CommandSink {
        match *self {}
    }
    fn schedule_generation(&self) -> u64 {
        match *self {}
    }
}
impl SpatializerInsertion for NoState {
    fn commit(self, _: &[(crate::AudioProcessorId, crate::AudioProcessor)]) {
        match self {}
    }
}
impl SpatializerHost for NoState {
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
    fn has_native_spatializer(&self, _: crate::AudioProcessorId, _: &str) -> bool {
        match *self {}
    }
    fn remove_native_spatializer(&mut self, _: crate::AudioProcessorId, _: &str) {
        match *self {}
    }
}

pub trait GraphTag {
    type Effect;
}
impl<H> GraphTag for H {
    type Effect = crate::EffectPreset;
}

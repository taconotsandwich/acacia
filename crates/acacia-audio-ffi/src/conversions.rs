use acacia_audio_core::AudioError;

mod buffering;
pub(crate) mod channels;
mod concurrency;
pub(crate) mod effects;
pub(crate) mod fade;
mod geometry;
mod granular;
mod listeners;
mod memory;
pub(crate) mod modulator;
mod reverb_zones;

pub trait FromFfi<T>: Sized {
    fn from_ffi(value: T) -> Result<Self, AudioError>;
}

pub trait IntoFfi<T> {
    fn into_ffi(self) -> T;
}

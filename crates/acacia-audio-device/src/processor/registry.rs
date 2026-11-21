pub use acacia_audio_mixer::processor::registry::AudioProcessor;
pub use acacia_audio_mixer::processor::registry::AudioProcessorId;
pub use acacia_audio_mixer::processor::registry::AudioProcessorKind;
pub type AudioProcessorRegistry = acacia_audio_mixer::processor::registry::AudioProcessorRegistry<
    crate::control_host::DeviceHost,
>;

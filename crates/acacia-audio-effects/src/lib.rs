//! Internal building block of `acacia-audio`; not a stable API.
//! Games use the `acacia-audio` facade.

pub mod cost;
pub mod effects;
pub mod engine;
pub mod time_pitch;

mod curve;

pub use cost::CpuCost;
pub use curve::{CurveShape, CurveShapeInternal};
pub use effects::config::parameters::AudioEffectConfigInternal;
pub use effects::parameter::prepared::PreparedAudioEffectParameterValueInternal;
pub use effects::parameter_id::AudioEffectParameterIdInternal;
pub use effects::sidechain::AudioEffectSidechainInternal;
pub use effects::{
    AudioEffectConfig, AudioEffectKind, AudioEffectParameterId, AudioEffectParameterInfo, AudioEffectParameterShape,
    AudioEffectParameterValue, AudioEffectProcessor, AudioEffectSidechain, AudioProcessorSnapshotError,
    PreparedAudioEffectParameterValue,
};

pub const MAX_EFFECTS: usize = 8;

pub fn validate_processor_name(name: &str) -> Result<(), acacia_audio_core::AudioError> {
    if name.trim().is_empty() || name.len() > 256 || name.contains('\0') {
        Err(acacia_audio_core::AudioError::InvalidParameter {
            name: "native audio processor",
            reason: "processor name must contain 1..256 bytes without NUL",
        })
    } else {
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests/processor_name.rs"]
mod processor_name_tests;

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;

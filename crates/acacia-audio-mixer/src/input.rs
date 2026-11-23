pub mod drift;
pub mod processing;
pub mod ring;
pub mod timestamp;
pub use processing::{
    AudioInputProcessingCapabilities, AudioInputProcessingMode, AudioInputProcessingOptions,
    AudioInputProcessingOptionsInternal, AudioInputProcessingState, AudioInputProcessingStatus,
    AudioInputProcessingVerificationInternal,
};
pub use timestamp::{AudioPcmRead, AudioTimestampSource};
const MAX_CHANNELS: u16 = acacia_audio_core::MAX_AUDIO_CHANNELS as u16;
pub mod types;
pub use drift::{AudioInputDriftOptions, AudioInputDriftStatus};
pub use types::{
    AudioInputDiagnostics, AudioInputFormat, AudioInputOptions, AudioInputOptionsInternal,
    AudioInputPosition,
};
mod device_format;
pub use device_format::DeviceFormat;

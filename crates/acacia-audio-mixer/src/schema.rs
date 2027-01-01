pub mod hdr;
pub mod output;
use acacia_audio_core::validation::{require, require_finite, require_non_negative, require_text};
pub use hdr::{AudioHdrConfig, AudioHdrReleaseMode};
pub use output::{AmbisonicOrder, AudioObjectConfig, SecondaryOutputConfig};

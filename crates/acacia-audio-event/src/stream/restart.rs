#[cfg(all(test, feature = "wav", not(target_arch = "wasm32")))]
#[path = "../tests/stream/restart.rs"]
mod tests;

#[cfg(all(test, feature = "wav", not(target_arch = "wasm32")))]
use crate::StreamBufferOptions;

#[cfg(all(test, feature = "wav", not(target_arch = "wasm32")))]
use acacia_audio_core::{AudioClip, AudioClipData, AudioError};

#[cfg(all(test, feature = "wav", not(target_arch = "wasm32")))]
#[path = "../tests/stream/prefetch.rs"]
mod prefetch_tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "../tests/stream/worker.rs"]
mod tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "../tests/stream/worker_memory.rs"]
mod memory_tests;

#[cfg(test)]
use acacia_audio_mixer::stream::set::{StreamCounter, StreamPermit, StreamSet};

#[cfg(test)]
#[cfg(feature = "wav")]
use acacia_audio_mixer::stream::set::StreamRequest;

#[cfg(test)]
#[cfg(feature = "wav")]
use acacia_audio_dsp::stream::source::StreamSource;
#[cfg(test)]
use acacia_audio_mixer::mixer::diagnostics::AudioDiagnostics;

#[cfg(test)]
use crate::{DspClock, RenderLimits};
#[cfg(test)]
use acacia_audio_core::AudioError;
#[cfg(test)]
#[cfg(feature = "wav")]
use acacia_audio_mixer::voice::stream::buffer::streaming_voice_with_capacity;

#[cfg(test)]
#[cfg(feature = "wav")]
use acacia_audio_core::AudioCodec;

#[cfg(test)]
#[cfg(feature = "wav")]
use acacia_audio_dsp::StreamBufferOptionsInternal;
#[cfg(test)]
use crossbeam_channel::Sender;

#[cfg(test)]
use acacia_audio_mixer::stream::worker::storage::WorkerStorage;
#[cfg(test)]
#[cfg(feature = "wav")]
use crossbeam_channel::Receiver;
#[cfg(test)]
use std::sync::Arc;
#[cfg(test)]
use std::sync::atomic::Ordering;

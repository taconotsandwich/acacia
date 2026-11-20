use acacia_scripting_core::{FfiAudioMemoryUsage, FfiAudioSampleMemory};

use crate::{AudioMemoryUsage, AudioSampleMemory};

impl From<AudioMemoryUsage> for FfiAudioMemoryUsage {
    fn from(value: AudioMemoryUsage) -> Self {
        Self {
            limit_bytes: value.limit_bytes,
            reserved_bytes: value.reserved_bytes,
            peak_bytes: value.peak_bytes,
            rejected_allocations: value.rejected_allocations,
        }
    }
}

impl From<AudioSampleMemory> for FfiAudioSampleMemory {
    fn from(value: AudioSampleMemory) -> Self {
        Self {
            limit_bytes: value.limit_bytes,
            pcm_bytes: value.pcm_bytes,
            encoded_bytes: value.encoded_bytes,
            peak_bytes: value.peak_bytes,
            rejected_allocations: value.rejected_allocations,
        }
    }
}

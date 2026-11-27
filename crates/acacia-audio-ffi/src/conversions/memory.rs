use super::IntoFfi;
use acacia_scripting_core::{FfiAudioMemoryUsage, FfiAudioSampleMemory};

use acacia_audio_core::{AudioMemoryUsage, AudioSampleMemory};

impl IntoFfi<FfiAudioMemoryUsage> for AudioMemoryUsage {
    fn into_ffi(self) -> FfiAudioMemoryUsage {
        let value = self;
        FfiAudioMemoryUsage {
            limit_bytes: value.limit_bytes,
            reserved_bytes: value.reserved_bytes,
            peak_bytes: value.peak_bytes,
            rejected_allocations: value.rejected_allocations,
        }
    }
}

impl IntoFfi<FfiAudioSampleMemory> for AudioSampleMemory {
    fn into_ffi(self) -> FfiAudioSampleMemory {
        let value = self;
        FfiAudioSampleMemory {
            limit_bytes: value.limit_bytes,
            pcm_bytes: value.pcm_bytes,
            encoded_bytes: value.encoded_bytes,
            peak_bytes: value.peak_bytes,
            rejected_allocations: value.rejected_allocations,
        }
    }
}

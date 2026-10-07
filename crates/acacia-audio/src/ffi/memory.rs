use acacia_scripting_core::abi::Out;
use acacia_scripting_core::ffi::access::read_resource;
use acacia_scripting_core::{FfiAudioMemoryUsage, StatusCode};

use super::{status_from_audio_error, value};
use crate::{AudioMemoryCategory, AudioMemoryUsage, AudioState};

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

fn category(raw: i32) -> Result<Option<AudioMemoryCategory>, StatusCode> {
    match raw {
        -1 => Ok(None),
        0 => Ok(Some(AudioMemoryCategory::Samples)),
        1 => Ok(Some(AudioMemoryCategory::Streams)),
        2 => Ok(Some(AudioMemoryCategory::Analysis)),
        3 => Ok(Some(AudioMemoryCategory::Recording)),
        4 => Ok(Some(AudioMemoryCategory::Dsp)),
        _ => Err(value::invalid("unknown audio memory category")),
    }
}

/// Category -1 selects the total.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_memory_usage(
    raw_category: i32,
    out: Out<'_, FfiAudioMemoryUsage>,
) -> StatusCode {
    let result = category(raw_category).and_then(|category| {
        read_resource::<AudioState, _>(|audio| audio.memory().usage(category).into())
    });
    value::write(out, result)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_set_memory_limit(raw_category: i32, bytes: u64) -> StatusCode {
    category(raw_category)
        .and_then(|category| {
            read_resource::<AudioState, _>(|audio| audio.memory().set_limit(category, bytes))?
                .map_err(status_from_audio_error)
        })
        .map_or_else(|status| status, |()| StatusCode::Ok)
}

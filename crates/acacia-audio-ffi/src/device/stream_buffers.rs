use crate::ffi_types::{FfiAudioStreamBufferOptions, FfiAudioStreamBufferStatus};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{self, In, Out};
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access::read_resource_optional;

use crate::value;
use acacia_audio_codec::stream::buffers::StreamBufferOptions;
use acacia_audio_device::AudioState;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_get_stream_buffers(out: Out<'_, FfiAudioStreamBufferOptions>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        let result = read_resource_optional::<AudioState, _>(AudioState::stream_buffers)
            .flatten()
            .map(|options| FfiAudioStreamBufferOptions {
                ring_ms: options.ring_ms,
                decode_frames: options.decode_frames,
                read_chunk_bytes: options.read_chunk_bytes,
                refill_percent: options.refill_percent,
                prebuffer_percent: options.prebuffer_percent,
            })
            .ok_or_else(|| {
                set_last_error("AudioState resource or world not found");
                StatusCode::InternalError
            });
        value::write(out, result)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_set_stream_buffers(options: In<'_, FfiAudioStreamBufferOptions>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let options = match abi::required(options) {
            Ok(options) => options,
            Err(err) => return report("options", err),
        };
        let options = StreamBufferOptions {
            ring_ms: options.ring_ms,
            decode_frames: options.decode_frames,
            read_chunk_bytes: options.read_chunk_bytes,
            refill_percent: options.refill_percent,
            prebuffer_percent: options.prebuffer_percent,
        };
        super::voice::with_audio_state_mut(|audio| audio.set_stream_buffers(options))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_get_stream_buffer_status(out: Out<'_, FfiAudioStreamBufferStatus>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        let result = read_resource_optional::<AudioState, _>(AudioState::stream_buffer_status)
            .flatten()
            .map(|status| FfiAudioStreamBufferStatus {
                active_decoders: status.active_decoders,
                pending_decoders: status.pending_decoders,
                buffered_frames: status.buffered_frames,
                capacity_frames: status.capacity_frames,
                requested_capacity_frames: status.requested_capacity_frames,
                refill_count: status.refill_count,
                decoded_frames: status.decoded_frames,
            })
            .ok_or_else(|| {
                set_last_error("AudioState resource or world not found");
                StatusCode::InternalError
            });
        value::write(out, result)
    })
}

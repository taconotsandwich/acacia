use crate::ffi_types::{FfiAudioStreamBufferOptions, FfiAudioStreamBufferStatus};
use acacia_ffi_abi::{self as abi, In, Out, SyncHandleTable};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::{report, set_last_error};

use crate::value;
use acacia_audio_codec::stream::buffers::AudioStreamBufferOptions;
use acacia_audio_device::AudioState;
use acacia_audio_voice::stream::prefetch::AudioStreamPrefetch;

static PREFETCHES: SyncHandleTable<AudioStreamPrefetch> = SyncHandleTable::new();

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_get_stream_buffers(out: Out<'_, FfiAudioStreamBufferOptions>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        let result = crate::read_audio_optional(AudioState::stream_buffers)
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
    acacia_ffi_abi::guard(|| {
        let options = match abi::required(options) {
            Ok(options) => options,
            Err(err) => return report("options", err),
        };
        let options = AudioStreamBufferOptions::default()
            .with_ring_ms(options.ring_ms)
            .with_decode_frames(options.decode_frames)
            .with_read_chunk_bytes(options.read_chunk_bytes)
            .with_refill_percent(options.refill_percent)
            .with_prebuffer_percent(options.prebuffer_percent);
        super::voice::with_audio_state_mut(|audio| audio.set_stream_buffers(options))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_get_stream_buffer_status(out: Out<'_, FfiAudioStreamBufferStatus>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        let result = crate::read_audio_optional(AudioState::stream_buffer_status)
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

/// Keeps the first block of a streamed clip decoded until the handle written
/// to `out` is released, so its voices start without waiting for the decoder.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_stream_prefetch_create(clip: u64, out: Out<'_, u64>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        let result = super::clip::resolve_audio_clip_handle(clip).and_then(|clip| {
            let prefetch =
                crate::read_audio(|audio| audio.prefetch_stream(&clip))?.map_err(super::status_from_audio_error)?;
            PREFETCHES
                .insert(prefetch)
                .ok_or_else(|| value::invalid("release unused stream prefetches before creating more"))
        });
        value::write(out, result)
    })
}

/// How many frames of the clip a prefetch keeps decoded.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_stream_prefetch_get_frames(handle: u64, out: Out<'_, u64>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let frames = PREFETCHES
            .with(handle, AudioStreamPrefetch::frames)
            .ok_or_else(|| value::invalid("stream prefetch is invalid or released"));
        value::write(out, frames)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_stream_prefetch_release(handle: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| match PREFETCHES.remove(handle) {
        Some(_) => StatusCode::Ok,
        None => value::invalid("stream prefetch is invalid or released"),
    })
}

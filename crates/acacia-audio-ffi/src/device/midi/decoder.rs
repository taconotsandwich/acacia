use super::*;
use crate::ffi_types::{FfiMidiDecodeResult, FfiMidiDecoderStatus};

/// Writes a new decoder handle to `out`. Storage is bounded by
/// `max_message_bytes`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_decoder_create(max_message_bytes: u32, out: Out<'_, u64>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        let result = MidiDecoder::new(max_message_bytes as usize)
            .map_err(status_from_audio_error)
            .and_then(|decoder| {
                insert(Entry::Decoder {
                    decoder,
                    limit: max_message_bytes as usize,
                })
            });
        value::write(out, result)
    })
}

/// Decode up to the first complete message. Consumed reports input bytes used;
/// byte_count is zero if no complete message arrived. Output capacity must be
/// at least the decoder's configured limit. Errors do not consume input.
///
/// # Safety
/// `data` must hold `length` readable bytes and `out` `capacity` writable
/// bytes, disjoint from each other. Null is allowed only for a zero length or
/// capacity.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_midi_decoder_read(
    id: u64,
    data: *const u8,
    length: i32,
    out: *mut u8,
    capacity: i32,
    result: Out<'_, FfiMidiDecodeResult>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: the caller promises `data` holds `length` readable bytes.
        let data = match unsafe { abi::slice(data, length) } {
            Ok(data) => data,
            Err(err) => return report("data", err),
        };
        // SAFETY: the caller promises `out` holds `capacity` writable bytes,
        // disjoint from `data`.
        let out = match unsafe { abi::out_slice(out, capacity) } {
            Ok(out) => out,
            Err(err) => return report("out", err),
        };
        if result.is_null() {
            return report("result", ArgError::Null { len: None });
        }
        let decoded = change(id, |entry| {
            let Entry::Decoder { decoder, limit } = entry else {
                return Err(value::invalid("MIDI handle is not a decoder"));
            };
            if out.len() < *limit {
                return Err(value::invalid(
                    "MIDI decoder output is smaller than its configured limit",
                ));
            }
            let mut decoded = FfiMidiDecodeResult {
                consumed: 0,
                byte_count: 0,
            };
            for byte in data {
                decoder.push(std::slice::from_ref(byte), |message| {
                    decoded.byte_count = abi::copy_exact(out, message).written as u32;
                });
                decoded.consumed += 1;
                if decoded.byte_count != 0 {
                    break;
                }
            }
            Ok(decoded)
        });
        value::write(result, decoded)
    })
}

/// Writes the decoder's counters to `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_decoder_status(id: u64, out: Out<'_, FfiMidiDecoderStatus>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let status = change(id, |entry| {
            let Entry::Decoder { decoder, .. } = entry else {
                return Err(value::invalid("MIDI handle is not a decoder"));
            };
            let status = decoder.status();
            Ok(FfiMidiDecoderStatus {
                messages: status.messages,
                malformed: status.malformed,
                oversized: status.oversized,
                partial_bytes: status.partial_bytes as u32,
            })
        });
        value::write(out, status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_decoder_reset(id: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        change(id, |entry| {
            let Entry::Decoder { decoder, .. } = entry else {
                return Err(value::invalid("MIDI handle is not a decoder"));
            };
            decoder.reset();
            Ok(())
        })
        .err()
        .unwrap_or(StatusCode::Ok)
    })
}

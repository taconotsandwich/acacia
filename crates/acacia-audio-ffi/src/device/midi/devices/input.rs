use super::*;
use crate::ffi_types::{FfiMidiDecoderStatus, FfiMidiInputInfo, FfiMidiInputStatus};
use acacia_audio_midi_io::MidiInputOptions;

/// Opens the input port whose ID is `port` and writes its handle to `out`.
///
/// # Safety
/// `port` must hold `length` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_midi_input_open(
    port: *const u8,
    length: i32,
    capacity: u32,
    max_message_bytes: u32,
    out: Out<'_, u64>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        // SAFETY: the caller passes `port` as readable for `length` bytes, as
        // this export's contract states.
        let port = unsafe { abi::utf8(port, length) };
        let result = value::name("port", port).and_then(|port| {
            register(|audio| {
                MidiInput::open(
                    audio,
                    port,
                    MidiInputOptions {
                        capacity,
                        max_message_bytes,
                    },
                )
                .map(|input| Device::Input(input, None))
            })
        });
        value::write(out, result)
    })
}

/// Writes the input's status to `out` and retains the same sample's error for
/// midi_device_text field 2.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_input_status(id: u64, out: Out<'_, FfiMidiInputStatus>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        let result = device(id, |device| {
            let Device::Input(input, error) = device else {
                return Err(value::invalid("MIDI device is not an input"));
            };
            let status = input.status();
            *error = status.last_error;
            Ok(FfiMidiInputStatus {
                decoder: FfiMidiDecoderStatus {
                    messages: status.decoder.messages,
                    malformed: status.decoder.malformed,
                    oversized: status.decoder.oversized,
                    partial_bytes: status.decoder.partial_bytes as u32,
                },
                dropped: status.dropped,
                buffered_bytes: status.buffered_bytes,
                buffered: status.buffered,
                flags: u8::from(status.closed)
                    | (u8::from(status.runtime_active) << 1)
                    | (u8::from(status.connected) << 2),
            })
        });
        value::write(out, result)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_input_next_bytes(id: u64) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        device(id, |device| {
            let Device::Input(input, _) = device else {
                return Err(value::invalid("MIDI device is not an input"));
            };
            Ok(input.next_message_bytes() as i32)
        })
        .unwrap_or(-1)
    })
}

/// Returns required bytes, zero for no message, or -1 for an error. Only a
/// sufficient destination consumes the message and writes info; a null `out`
/// with zero capacity is a size query.
///
/// # Safety
/// A non-null `out` must hold `capacity` initialized, writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_midi_input_read(
    id: u64,
    out: *mut u8,
    capacity: i32,
    info: Out<'_, FfiMidiInputInfo>,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        if info.is_null() {
            report("info", ArgError::Null { len: None });
            return -1;
        }
        // SAFETY: the caller passes `out` as null with zero capacity or writable
        // for `capacity` bytes, as this export's contract states.
        let out = match unsafe { abi::slice_mut(out, capacity) } {
            Ok(out) => out,
            Err(err) => {
                report("out", err);
                return -1;
            }
        };
        device(id, |device| {
            let Device::Input(input, _) = device else {
                return Err(value::invalid("MIDI device is not an input"));
            };
            let count = input.next_message_bytes();
            if count == 0 || out.len() < count {
                return Ok(count as i32);
            }
            let value = input
                .read(&mut out[..count])
                .map_err(status_from_audio_error)?
                .ok_or_else(|| value::invalid("MIDI message disappeared"))?;
            info.write(FfiMidiInputInfo {
                timestamp_micros: value.timestamp_micros,
                dsp_sample: value.dsp_sample,
                byte_count: value.byte_count,
                clock_paused: u8::from(value.clock_paused),
            });
            Ok(count as i32)
        })
        .unwrap_or(-1)
    })
}

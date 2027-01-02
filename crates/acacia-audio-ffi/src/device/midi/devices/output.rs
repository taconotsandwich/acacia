use super::*;
use crate::ffi_types::FfiMidiOutputStatus;
use acacia_audio_midi::MidiQueueOptions;
use acacia_audio_midi_io::{MidiOutputInternal as _, MidiScheduleId, MidiScheduleIdInternal as _};

/// Opens the output port whose ID is `port` and writes its handle to `out`.
///
/// # Safety
/// `port` must hold `length` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_midi_output_open(
    port: *const u8,
    length: i32,
    capacity: u32,
    max_bytes: u32,
    out: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        // SAFETY: the caller passes `port` as readable for `length` bytes, as
        // this export's contract states.
        let port = unsafe { abi::utf8(port, length) };
        let result = value::name("port", port).and_then(|port| {
            register(|audio| {
                MidiOutput::open(
                    audio,
                    port,
                    MidiQueueOptions::default()
                        .with_capacity(capacity)
                        .with_max_bytes(max_bytes),
                )
                .map(|output| Device::Output(output, None))
            })
        });
        value::write(out, result)
    })
}

pub fn output<T>(id: u64, f: impl FnOnce(&MidiOutput) -> Result<T, StatusCode>) -> Result<T, StatusCode> {
    device(id, |device| {
        let Device::Output(output, _) = device else {
            return Err(value::invalid("MIDI device is not an output"));
        };
        f(output)
    })
}

/// Writes the output's status to `out` and retains the same sample's error
/// for midi_device_text field 2.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_output_status(id: u64, out: Out<'_, FfiMidiOutputStatus>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        let result = device(id, |device| {
            let Device::Output(output, error) = device else {
                return Err(value::invalid("MIDI device is not an output"));
            };
            let status = output.status();
            *error = status.last_error;
            Ok(FfiMidiOutputStatus {
                queue: super::super::scheduler::queue_status(status.queue),
                sent: status.sent,
                failed: status.failed,
                flags: u8::from(status.closed) | (u8::from(status.connected) << 1),
            })
        });
        value::write(out, result)
    })
}

/// Queues `data` on the output for `time` and writes its schedule ID to `out`.
///
/// # Safety
/// `data` must hold `length` readable bytes, or be null for zero length.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_midi_output_schedule(
    id: u64,
    time_kind: u8,
    time: u64,
    data: *const u8,
    length: i32,
    out: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        // SAFETY: the caller passes `data` as readable for `length` bytes, as
        // this export's contract states.
        let data = unsafe { abi::slice(data, length) };
        let result = super::super::message_bytes(data).and_then(|bytes| {
            let at = super::super::super::schedule::resolve(time_kind, time).map_err(status_from_audio_error)?;
            output(id, |output| {
                output
                    .schedule_bytes(at, bytes)
                    .map(MidiScheduleId::value)
                    .map_err(status_from_audio_error)
            })
        });
        value::write(out, result)
    })
}

/// Sends `data` on the output now and writes its schedule ID to `out`.
///
/// # Safety
/// `data` must hold `length` readable bytes, or be null for zero length.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_midi_output_send(
    id: u64,
    data: *const u8,
    length: i32,
    out: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        // SAFETY: the caller passes `data` as readable for `length` bytes, as
        // this export's contract states.
        let data = unsafe { abi::slice(data, length) };
        let result = super::super::message_bytes(data).and_then(|bytes| {
            output(id, |output| {
                output
                    .send_bytes(bytes)
                    .map(MidiScheduleId::value)
                    .map_err(status_from_audio_error)
            })
        });
        value::write(out, result)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_output_cancel(id: u64, schedule: u64) -> u8 {
    acacia_ffi_abi::guard(|| {
        output(id, |output| {
            Ok(u8::from(output.cancel(MidiScheduleId::from_raw(schedule))))
        })
        .unwrap_or(super::super::super::FFI_ERROR_BOOL)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_output_clear(id: u64) -> i32 {
    acacia_ffi_abi::guard(|| output(id, |output| Ok(output.clear() as i32)).unwrap_or(-1))
}

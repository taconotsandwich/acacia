use super::*;
use crate::ffi_types::{FfiMidiDispatchInfo, FfiMidiQueueStatus};
use acacia_audio_device::AudioState;
use acacia_audio_midi::MidiQueueOptions;
use acacia_audio_midi_io::{MidiScheduleId, MidiScheduleIdInternal as _, MidiSchedulerInternal as _};
use acacia_scripting_core::ffi::access::read_resource;

fn scheduler<T>(id: u64, f: impl FnOnce(&mut MidiScheduler) -> Result<T, StatusCode>) -> Result<T, StatusCode> {
    change(id, |entry| {
        let Entry::Scheduler(scheduler) = entry else {
            return Err(value::invalid("MIDI handle is not a scheduler"));
        };
        f(scheduler)
    })
}

pub(super) fn queue_status(value: acacia_audio_midi_io::MidiQueueStatus) -> FfiMidiQueueStatus {
    FfiMidiQueueStatus {
        pending_bytes: value.pending_bytes,
        accepted: value.accepted,
        dispatched: value.dispatched,
        cancelled: value.cancelled,
        rejected: value.rejected,
        late: value.late,
        pending: value.pending,
        active: u8::from(value.active),
    }
}

/// Writes a new scheduler handle to `out`. Requires the current world's
/// AudioState.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_scheduler_create(capacity: u32, max_bytes: u32, out: Out<'_, u64>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        let result =
            read_resource::<AudioState, _>(|audio| MidiScheduler::new(audio, MidiQueueOptions { capacity, max_bytes }))
                .and_then(|value| value.map_err(status_from_audio_error))
                .and_then(|value| insert(Entry::Scheduler(value)));
        value::write(out, result)
    })
}

/// Queues `data` for `time` and writes its schedule ID to `out`.
///
/// # Safety
/// `data` must hold `length` readable bytes, or be null for zero length.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_midi_scheduler_schedule(
    id: u64,
    time_kind: u8,
    time: u64,
    data: *const u8,
    length: i32,
    out: Out<'_, u64>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        // SAFETY: the caller promises `data` holds `length` readable bytes.
        let data = unsafe { abi::slice(data, length) };
        let result = message_bytes(data).and_then(|bytes| {
            let time = super::super::schedule::resolve(time_kind, time).map_err(status_from_audio_error)?;
            scheduler(id, |scheduler| {
                scheduler
                    .schedule_bytes(time, bytes)
                    .map(MidiScheduleId::raw)
                    .map_err(status_from_audio_error)
            })
        });
        value::write(out, result)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_scheduler_cancel(id: u64, schedule: u64) -> u8 {
    acacia_scripting_core::abi::guard(|| {
        scheduler(id, |scheduler| {
            Ok(u8::from(scheduler.cancel(MidiScheduleId::from_raw(schedule))))
        })
        .unwrap_or(super::super::FFI_ERROR_BOOL)
    })
}

/// Returns the count removed, or -1 on an invalid handle.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_scheduler_clear(id: u64) -> i32 {
    acacia_scripting_core::abi::guard(|| scheduler(id, |scheduler| Ok(scheduler.clear() as i32)).unwrap_or(-1))
}

/// Writes the queue's counters to `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_scheduler_status(id: u64, out: Out<'_, FfiMidiQueueStatus>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        value::write(out, scheduler(id, |scheduler| Ok(queue_status(scheduler.status()))))
    })
}

/// Returns the next due message's required length, zero when none is due, or
/// -1 on error. Only a sufficient destination consumes the message and writes
/// info. Short destinations and size queries (a null `out`) leave all queue
/// counters intact.
///
/// # Safety
/// A non-null `out` must hold `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_midi_scheduler_read(
    id: u64,
    out: *mut u8,
    capacity: i32,
    info: Out<'_, FfiMidiDispatchInfo>,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: the caller promises a non-null `out` holds `capacity` writable
        // bytes.
        let out = match unsafe { abi::query_out_slice(out, capacity) } {
            Ok(out) => out,
            Err(err) => {
                report("out", err);
                return -1;
            }
        };
        if info.is_null() {
            report("info", ArgError::Null { len: None });
            return -1;
        }
        scheduler(id, |scheduler| {
            let mut required = 0;
            let dispatch = scheduler
                .pop_due_if(|message| {
                    required = message.as_bytes().len();
                    out.len() >= required
                })
                .map_err(status_from_audio_error)?;
            if let Some(dispatch) = dispatch {
                let copied = abi::copy_exact(out, dispatch.message.as_bytes());
                info.write(FfiMidiDispatchInfo {
                    id: dispatch.id.raw(),
                    scheduled_sample: dispatch.scheduled_sample,
                    actual_sample: dispatch.actual_sample,
                    byte_count: copied.written as u32,
                });
            }
            Ok(required as i32)
        })
        .unwrap_or(-1)
    })
}

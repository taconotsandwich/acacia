use acacia_audio_clock::clock::deadline::BeatClockSchedulingInternal;
use acacia_audio_clock::ports::ScheduleHost as _;
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, OnceLock};

use super::status_from_audio_error;
use crate::value;
use acacia_audio_clock::BeatClock;
use acacia_audio_clock::ScheduledTime;
use acacia_audio_core::AudioError;
use acacia_audio_device::AudioState;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::ffi::access::{read_resource, write_resource};
use acacia_scripting_core::handle_ids::alloc_handle;

static SCHEDULES: OnceLock<Mutex<HashMap<u64, ScheduledTime>>> = OnceLock::new();
pub(crate) fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "musical schedule",
        reason,
    }
}

fn schedules() -> Result<MutexGuard<'static, HashMap<u64, ScheduledTime>>, AudioError> {
    SCHEDULES
        .get_or_init(Mutex::default)
        .lock()
        .map_err(|_| invalid("registry is unavailable"))
}
pub(crate) fn resolve(kind: u8, value: u64) -> Result<ScheduledTime, AudioError> {
    match kind {
        0 => Ok(ScheduledTime::DspSample(value)),
        1 => schedules()?
            .get(&value)
            .cloned()
            .ok_or_else(|| invalid("handle is invalid or released")),
        _ => Err(invalid("time kind must be sample (0) or musical schedule (1)")),
    }
}

/// Retain a position on the world's musical clock. Releasing the handle does
/// not cancel a start or stop that already retained it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clock_schedule_beat(beat: f64, out: Out<'_, u64>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| create_schedule(out, |_| Ok(beat)))
}

/// Retain the next position on a musical grid, inclusive of the current sample.
/// Immediate (kind 0) is not a grid and is rejected.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clock_schedule_quantized(kind: u8, multiple: u8, out: Out<'_, u64>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let quantization = match super::clock::quantization(kind, multiple) {
            Ok(value) => value,
            Err(status) => return status,
        };
        create_schedule(out, |clock| clock.quantized_beat(quantization))
    })
}

fn create_schedule(out: Out<'_, u64>, beat: impl FnOnce(&BeatClock) -> Result<f64, AudioError>) -> StatusCode {
    let out = match value::output(out) {
        Ok(out) => out,
        Err(status) => return status,
    };
    let mut registry = match schedules() {
        Ok(registry) => registry,
        Err(error) => return status_from_audio_error(error),
    };
    if registry.len() >= 4096 {
        return value::invalid("release unused schedule handles before creating more");
    }
    let (clock, sink, generation) = match read_resource::<AudioState, _>(|state| {
        (
            state.clock_handle(),
            acacia_audio_clock::ports::ScheduleHost::deadline_sink(state),
            state.schedule_generation(),
        )
    }) {
        Ok(value) => value,
        Err(status) => return status,
    };
    let time = match write_resource::<BeatClock, _>(|musical| {
        let beat = beat(musical)?;
        musical.retain_beat(clock, sink, generation, beat)
    }) {
        Ok(Ok(time)) => time,
        Ok(Err(error)) => return status_from_audio_error(error),
        Err(status) => return status,
    };
    let handle = alloc_handle();
    registry.insert(handle, time);
    out.write(handle);
    StatusCode::Ok
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_schedule_release(handle: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        match schedules().and_then(|mut registry| {
            registry
                .remove(&handle)
                .ok_or_else(|| invalid("handle is invalid or released"))
        }) {
            Ok(_) => StatusCode::Ok,
            Err(error) => status_from_audio_error(error),
        }
    })
}

/// Last deadline accepted by the render thread; queued tempo changes may not
/// yet be reflected. The first rendered use freezes this shared boundary.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_schedule_read(handle: u64, out: Out<'_, u64>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        value::write(
            out,
            resolve(1, handle)
                .map(|time| time.dsp_sample())
                .map_err(status_from_audio_error),
        )
    })
}

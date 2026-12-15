use crate::ffi_types::{FfiAudioAutomationPoint, FfiAudioAutomationTarget};
use acacia_audio_clock::clock::automation::control::ClockAutomationTargetInternal;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{self, ArgError, In, Out};
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access::{read_resource_optional, write_resource};

use super::status_from_audio_error;
use crate::value::{self, invalid};
use acacia_audio_clock::{AutomationCurve, AutomationHandle, AutomationPoint, ClockAutomationTarget};
use acacia_audio_core::{AudioError, BusId, VoiceId};
use acacia_audio_device::{AudioMixer, AudioState};

pub(crate) fn resolve(point: FfiAudioAutomationPoint) -> Result<AutomationPoint, StatusCode> {
    Ok(AutomationPoint {
        dsp_sample: point.dsp_sample,
        value: point.value,
        shape: crate::conversions::fade::resolve_fade(0.0, point.shape)
            .map_err(status_from_audio_error)?
            .shape,
    })
}

fn resolve_points(points: &[FfiAudioAutomationPoint]) -> Result<Vec<AutomationPoint>, StatusCode> {
    if points.len() > AutomationCurve::MAX_POINTS {
        return Err(invalid("too many automation points"));
    }
    points.iter().map(|point| resolve(*point)).collect()
}

/// The target a script passed, refused when null, when a gain or pan target
/// carries send routing fields, or when a non-effect target carries effect
/// identity fields. Tap zero is post-fader, one pre-fader.
fn resolve_target(target: In<'_, FfiAudioAutomationTarget>) -> Result<ClockAutomationTarget, StatusCode> {
    let target = abi::required(target).map_err(|err| report("target", err))?;
    let owner = target.owner;
    if !matches!(target.kind, 5 | 6) && (target.generation != 0 || target.slot != 0 || target.index != 0) {
        return Err(invalid("non-effect targets do not accept effect identity fields"));
    }
    if matches!(target.kind, 0..=2 | 7) && (target.destination != 0 || target.tap != 0) {
        return Err(invalid("voice controls and bus gain do not accept send routing fields"));
    }
    match target.kind {
        0 => Ok(ClockAutomationTarget::VoiceGain(VoiceId(owner))),
        1 => Ok(ClockAutomationTarget::VoicePan(VoiceId(owner))),
        2 => Ok(ClockAutomationTarget::BusGain(BusId(owner))),
        7 => Ok(ClockAutomationTarget::VoiceTransposition(VoiceId(owner))),
        3 => Ok(ClockAutomationTarget::VoiceSend {
            voice: VoiceId(owner),
            bus: BusId(target.destination),
            tap: super::routing::tap(target.tap).map_err(status_from_audio_error)?,
        }),
        4 => Ok(ClockAutomationTarget::BusSend {
            source: BusId(owner),
            destination: BusId(target.destination),
            tap: super::routing::tap(target.tap).map_err(status_from_audio_error)?,
        }),
        5 | 6 => {
            if target.generation == 0
                || target.slot as usize >= acacia_audio_effects::MAX_EFFECTS
                || target.index as usize >= acacia_audio_effects::dsp::MAX_DSP_PARAMETERS
                || target.destination != 0
                || target.tap != 0
            {
                return Err(invalid("invalid effect automation target"));
            }
            Ok(ClockAutomationTarget::EffectParameter {
                effect: acacia_audio_clock::EffectHandle {
                    target: if target.kind == 5 {
                        acacia_audio_clock::EffectTarget::Voice(VoiceId(owner))
                    } else {
                        acacia_audio_clock::EffectTarget::Bus(BusId(owner))
                    },
                    slot: target.slot as usize,
                    generation: target.generation,
                },
                index: target.index as usize,
            })
        }
        _ => Err(invalid("unknown clock automation target")),
    }
}

fn change<T>(
    target: ClockAutomationTarget,
    voice: impl FnOnce(&mut AudioState) -> Result<T, AudioError>,
    bus: impl FnOnce(&mut AudioMixer) -> Result<T, AudioError>,
) -> Result<T, StatusCode> {
    if target.is_bus() {
        return super::mixer::change(bus);
    }
    match write_resource::<AudioState, _>(voice) {
        Ok(result) => result.map_err(status_from_audio_error),
        Err(_) => {
            set_last_error("AudioState resource or world not found");
            Err(StatusCode::InternalError)
        }
    }
}

fn edit(
    target: In<'_, FfiAudioAutomationTarget>,
    id: u64,
    voice: impl FnOnce(&mut AudioState, AutomationHandle) -> Result<(), AudioError>,
    bus: impl FnOnce(&mut AudioMixer, AutomationHandle) -> Result<(), AudioError>,
) -> StatusCode {
    let target = match resolve_target(target) {
        Ok(target) => target,
        Err(error) => return error,
    };
    let handle = AutomationHandle::from_parts(id, target);
    change(target, |state| voice(state, handle), |mixer| bus(mixer, handle))
        .map_or_else(|error| error, |()| StatusCode::Ok)
}

/// Schedule a curve on a target, replacing the target's prior handle.
///
/// # Safety
/// `pointer` must be null or point to `count` readable elements.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_automation_schedule(
    target: In<'_, FfiAudioAutomationTarget>,
    pointer: *const FfiAudioAutomationPoint,
    count: i32,
    out_id: Out<'_, u64>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_id.is_null() {
            return report("out_id", ArgError::Null { len: None });
        }
        let target = match resolve_target(target) {
            Ok(target) => target,
            Err(error) => return error,
        };
        // SAFETY: the caller passes `pointer` as null or readable for `count`
        // elements, as this export's contract states.
        let points = match unsafe { abi::slice(pointer, count) } {
            Ok(points) => points,
            Err(err) => return report("pointer", err),
        };
        let points = match resolve_points(points) {
            Ok(points) => points,
            Err(error) => return error,
        };
        value::write(
            out_id,
            change(
                target,
                |state| state.schedule_automation(target, &points),
                |mixer| mixer.schedule_automation(target, &points),
            )
            .map(AutomationHandle::id),
        )
    })
}

/// Replace a handle's points; zero points expose the underlying control.
///
/// # Safety
/// `pointer` must be null or point to `count` readable elements.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_automation_replace(
    target: In<'_, FfiAudioAutomationTarget>,
    id: u64,
    pointer: *const FfiAudioAutomationPoint,
    count: i32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: the caller passes `pointer` as null or readable for `count`
        // elements, as this export's contract states.
        let points = match unsafe { abi::slice(pointer, count) } {
            Ok(points) => points,
            Err(err) => return report("pointer", err),
        };
        let points = match resolve_points(points) {
            Ok(points) => points,
            Err(error) => return error,
        };
        edit(
            target,
            id,
            |state, handle| state.replace_automation(handle, &points),
            |mixer, handle| mixer.replace_automation(handle, &points),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_automation_add_point(
    target: In<'_, FfiAudioAutomationTarget>,
    id: u64,
    dsp_sample: u64,
    value: f32,
    shape: u8,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let point = match resolve(FfiAudioAutomationPoint {
            dsp_sample,
            value,
            shape,
        }) {
            Ok(point) => point,
            Err(error) => return error,
        };
        edit(
            target,
            id,
            |state, handle| state.add_automation_point(handle, point),
            |mixer, handle| mixer.add_automation_point(handle, point),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_automation_remove_points(
    target: In<'_, FfiAudioAutomationTarget>,
    id: u64,
    first: u64,
    last: u64,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        edit(
            target,
            id,
            |state, handle| state.remove_automation_points(handle, first..=last),
            |mixer, handle| mixer.remove_automation_points(handle, first..=last),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_automation_cancel(target: In<'_, FfiAudioAutomationTarget>, id: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        edit(
            target,
            id,
            |state, handle| state.cancel_automation(handle),
            |mixer, handle| mixer.cancel_automation(handle),
        )
    })
}

/// Returns count, or -1 on error. A null or short buffer is left untouched.
///
/// # Safety
/// `out` must be null or point to `capacity` writable elements.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_automation_get_points(
    target: In<'_, FfiAudioAutomationTarget>,
    id: u64,
    out: *mut FfiAudioAutomationPoint,
    capacity: i32,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // elements, as this export's contract states.
        let out = match unsafe { abi::query_out_slice(out, capacity) } {
            Ok(out) => out,
            Err(err) => {
                report("out", err);
                return -1;
            }
        };
        let Ok(target) = resolve_target(target) else {
            return -1;
        };
        let handle = AutomationHandle::from_parts(id, target);
        let copy = |points: &[AutomationPoint]| {
            if let Some(front) = out.get_mut(..points.len()) {
                for (slot, point) in front.iter_mut().zip(points) {
                    slot.write(FfiAudioAutomationPoint {
                        dsp_sample: point.dsp_sample,
                        value: point.value,
                        shape: point.shape as u8,
                    });
                }
            }
            points.len() as i32
        };
        let result = if target.is_bus() {
            super::mixer::read(|mixer| mixer.automation_points(handle).map(copy))
        } else {
            read_resource_optional::<AudioState, _>(|state| state.automation_points(handle).map(copy))
                .flatten()
                .ok_or_else(|| {
                    set_last_error("AudioState resource or world not found");
                    StatusCode::InternalError
                })
                .and_then(|result| result.map_err(status_from_audio_error))
        };
        result.unwrap_or(-1)
    })
}

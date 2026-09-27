use acacia_scripting_core::abi;
use acacia_scripting_core::error_buffer::report;
use acacia_scripting_core::ffi::access::read_resource_optional;
use acacia_scripting_core::{FfiAudioFadePoint, StatusCode};

use super::{status_from_audio_error, value::invalid};
use crate::{AudioError, AudioMixer, AudioState, BusId, FadeCurve, FadePoint, VoiceId};

fn resolve(point: FfiAudioFadePoint) -> Result<FadePoint, StatusCode> {
    Ok(FadePoint {
        dsp_sample: point.dsp_sample,
        volume: point.volume,
        shape: super::options::resolve_fade(0.0, point.shape)
            .map_err(status_from_audio_error)?
            .shape,
    })
}

fn mutate(
    target: u8,
    voice: impl FnOnce(&mut AudioState) -> Result<(), AudioError>,
    bus: impl FnOnce(&mut AudioMixer) -> Result<(), AudioError>,
) -> StatusCode {
    match target {
        0 => super::voice::with_audio_state_mut(voice),
        1 => super::mixer::mutate(bus),
        _ => invalid("fade target must be a voice (0) or bus (1)"),
    }
}

/// Atomically replace a target's curve; count zero clears it.
///
/// # Safety
/// `points` must be null or point to `count` readable elements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_set_fade_points(
    target: u8,
    id: u32,
    points: *const FfiAudioFadePoint,
    count: i32,
) -> StatusCode {
    // SAFETY: the caller passes `points` as null or readable for `count`
    // elements, as this export's contract states.
    let points = match unsafe { abi::slice(points, count) } {
        Ok(points) => points,
        Err(err) => return report("points", err),
    };
    if points.len() > FadeCurve::MAX_POINTS {
        return invalid("too many fade points");
    }
    let points = match points
        .iter()
        .map(|point| resolve(*point))
        .collect::<Result<Vec<_>, _>>()
    {
        Ok(points) => points,
        Err(error) => return error,
    };
    mutate(
        target,
        |state| state.set_fade_points(VoiceId(id), &points),
        |mixer| mixer.set_bus_fade_points(BusId(id), &points),
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_add_fade_point(
    target: u8,
    id: u32,
    dsp_sample: u64,
    volume: f32,
    shape: u8,
) -> StatusCode {
    let point = match resolve(FfiAudioFadePoint {
        dsp_sample,
        volume,
        shape,
    }) {
        Ok(point) => point,
        Err(error) => return error,
    };
    mutate(
        target,
        |state| state.add_fade_point(VoiceId(id), point),
        |mixer| mixer.add_bus_fade_point(BusId(id), point),
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_remove_fade_points(
    target: u8,
    id: u32,
    first: u64,
    last: u64,
) -> StatusCode {
    mutate(
        target,
        |state| state.remove_fade_points(VoiceId(id), first..=last),
        |mixer| mixer.remove_bus_fade_points(BusId(id), first..=last),
    )
}

/// Returns count, or -1 on error. A null or short buffer is left untouched.
///
/// # Safety
/// `out` must be null or point to `capacity` writable elements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_get_fade_points(
    target: u8,
    id: u32,
    out: *mut FfiAudioFadePoint,
    capacity: i32,
) -> i32 {
    // SAFETY: the caller passes `out` as null or writable for `capacity`
    // elements, as this export's contract states.
    let out = match unsafe { abi::query_out_slice(out, capacity) } {
        Ok(out) => out,
        Err(err) => {
            report("out", err);
            return -1;
        }
    };
    let copy = |points: &[FadePoint]| {
        if let Some(front) = out.get_mut(..points.len()) {
            for (slot, point) in front.iter_mut().zip(points) {
                slot.write(FfiAudioFadePoint {
                    dsp_sample: point.dsp_sample,
                    volume: point.volume,
                    shape: point.shape as u8,
                });
            }
        }
        points.len() as i32
    };
    let result = match target {
        0 => read_resource_optional::<AudioState, _>(|state| {
            state.fade_points(VoiceId(id)).map(copy)
        })
        .flatten()
        .ok_or_else(|| {
            acacia_scripting_core::error_buffer::set_last_error(
                "AudioState resource or world not found",
            );
            StatusCode::InternalError
        })
        .and_then(|result| result.map_err(status_from_audio_error)),
        1 => super::mixer::read(|mixer| mixer.bus_fade_points(BusId(id)).map(copy)),
        _ => Err(invalid("fade target must be a voice (0) or bus (1)")),
    };
    result.unwrap_or(-1)
}

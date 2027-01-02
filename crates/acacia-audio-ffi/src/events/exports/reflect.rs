use acacia_scripting_core::StatusCode;

use crate::device::voice::with_audio_state_mut;
use acacia_audio_spatial::schema::{AudioDiffractionSettings, AudioReflectSettings};
use acacia_ffi_abi::{self as abi, ArgError, Out};
use acacia_scripting_core::error_buffer::report;

/// `enabled` zero turns reflections off and the other values still validate.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_reflect_set_settings(
    enabled: u8,
    max_order: u8,
    max_reflections: u16,
    max_distance: f32,
    level_db: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        with_audio_state_mut(|state| {
            state.set_reflection_settings(
                AudioReflectSettings::default()
                    .with_enabled(enabled != 0)
                    .with_max_order(max_order)
                    .with_max_reflections(max_reflections)
                    .with_max_distance(max_distance)
                    .with_level_db(level_db),
            )
        })
    })
}

/// Reads how rooms turn into early reflections. A null output is refused and
/// leaves the others unwritten.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_reflect_get_settings(
    enabled: Out<'_, u8>,
    max_order: Out<'_, u8>,
    max_reflections: Out<'_, u16>,
    max_distance: Out<'_, f32>,
    level_db: Out<'_, f32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let outputs = [
            ("enabled", enabled.is_null()),
            ("max_order", max_order.is_null()),
            ("max_reflections", max_reflections.is_null()),
            ("max_distance", max_distance.is_null()),
            ("level_db", level_db.is_null()),
        ];
        if let Some((name, _)) = outputs.into_iter().find(|(_, null)| *null) {
            return report(name, ArgError::Null { len: None });
        }
        match crate::read_audio(|state| *state.reflection_settings()) {
            Ok(settings) => {
                enabled.write(u8::from(settings.enabled));
                max_order.write(settings.max_order);
                max_reflections.write(settings.max_reflections);
                max_distance.write(settings.max_distance);
                level_db.write(settings.level_db);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Sets how sound bends through portals. `points` holds `count` floats, a
/// turn in radians and the obstruction it picks up for each point. `shape` is
/// 0 linear, 1 ease in, 2 ease out, 3 S-curve, 4 log, 5 exponential or 6
/// constant.
///
/// # Safety
///
/// `points` is null with a zero `count`, or points to `count` readable floats.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_reflect_set_diffraction(
    max_portals: u8,
    shape: u8,
    points: *const f32,
    count: u32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `points` as readable for `count` floats, as
        // this export's contract states.
        let points = match unsafe { abi::slice(points, count) } {
            Ok(points) => points,
            Err(err) => return report("points", err),
        };
        let Some(shape) = crate::conversions::fade::curve_shape(shape) else {
            return crate::value::invalid("curve shape must be in 0..=6");
        };
        let (points, []) = points.as_chunks::<2>() else {
            return crate::value::invalid("diffraction points must hold two floats each");
        };
        with_audio_state_mut(|state| {
            state.set_diffraction_settings(
                AudioDiffractionSettings::default()
                    .with_max_portals(max_portals)
                    .with_points(
                        points
                            .iter()
                            .map(|&[angle, obstruction]| (angle, obstruction))
                            .collect(),
                    )
                    .with_shape(shape),
            )
        })
    })
}

/// Reads how sound bends through portals. Returns the number of floats in the
/// point list, -1 on failure, and writes the list only when `capacity` holds
/// all of it.
///
/// # Safety
///
/// `points` is null or points to at least `capacity` writable floats.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_reflect_get_diffraction(
    max_portals: Out<'_, u8>,
    shape: Out<'_, u8>,
    points: *mut f32,
    capacity: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        for (name, null) in [("max_portals", max_portals.is_null()), ("shape", shape.is_null())] {
            if null {
                report(name, ArgError::Null { len: None });
                return -1;
            }
        }
        // SAFETY: the caller passes `points` as null or writable for `capacity`
        // floats, as this export's contract states.
        let out = match unsafe { abi::query_out_slice(points, capacity) } {
            Ok(out) => out,
            Err(err) => {
                report("points", err);
                return -1;
            }
        };
        crate::read_audio(|state| {
            let settings = state.diffraction_settings();
            max_portals.write(settings.max_portals);
            shape.write(settings.shape as u8);
            let values: Vec<f32> = settings
                .points
                .iter()
                .flat_map(|&(angle, obstruction)| [angle, obstruction])
                .collect();
            abi::copy_exact(out, &values).required as i32
        })
        .unwrap_or(-1)
    })
}

#[cfg(test)]
#[path = "../../tests/events/ffi_reflect.rs"]
pub(crate) mod tests;

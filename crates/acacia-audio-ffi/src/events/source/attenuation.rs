use super::core::AudioSourceFfiDomain;
use crate::device::source_data::source_data;
use crate::ffi_types::{FfiAudioAttenuationPoint, FfiAudioSource};
use acacia_audio_device::AudioState;
use acacia_audio_mixer::components::AudioSourceComponent;
use acacia_audio_spatial::spatial::PreparedAttenuation;
use acacia_audio_spatial::spatial::attenuation::{AudioAttenuation, AudioAttenuationMode, AudioAttenuationPoint};
use acacia_ffi_abi as abi;
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::{FfiEntity, StatusCode, script_commands};

fn error(message: &str, status: StatusCode) -> StatusCode {
    set_last_error(message);
    status
}

/// Copies the source's custom attenuation points into `out` when it holds
/// them all, and returns how many there are.
///
/// # Safety
///
/// `out` is null or points to `capacity` writable points.
unsafe fn read_curve<D: AudioSourceFfiDomain>(
    entity: FfiEntity,
    out: *mut FfiAudioAttenuationPoint,
    capacity: i32,
) -> i32 {
    // SAFETY: the caller passes `out` as null or writable for `capacity`
    // points.
    let out = match unsafe { abi::query_out_slice(out, capacity) } {
        Ok(out) => out,
        Err(err) => {
            report("out", err);
            return -1;
        }
    };
    read_world(|world| {
        let entity = acacia_core::Entity::from(entity);
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return -1;
        }
        let Some(component) = world.get_component::<D::Component>(entity) else {
            set_last_error(&format!("entity has no {}", D::COMPONENT_NAME));
            return -1;
        };
        let settings = component.settings();
        let data = script_commands::overlay_get_value::<FfiAudioSource>(entity, D::OVERLAY_KEY)
            .unwrap_or_else(|| source_data(settings));
        if data.falloff_model != 4 {
            return 0;
        }
        let pending = script_commands::overlay_get_value::<PreparedAttenuation>(entity, D::CURVE_KEY);
        let model = pending.as_deref().unwrap_or(&settings.attenuation_model);
        let AudioAttenuationMode::Custom { curve } = model else {
            return 0;
        };
        let Ok(count) = i32::try_from(curve.len()) else {
            set_last_error("attenuation curve exceeds output count range");
            return -1;
        };
        if let Some(front) = out.get_mut(..curve.len()) {
            for (slot, &AudioAttenuationPoint { distance, gain }) in front.iter_mut().zip(curve) {
                slot.write(FfiAudioAttenuationPoint { distance, gain });
            }
        }
        count
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        -1
    })
}

fn apply<D: AudioSourceFfiDomain>(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    attenuation: AudioAttenuation,
) -> StatusCode {
    if !world.is_alive(entity) {
        return error("entity is not alive", StatusCode::EntityDead);
    }
    let Some(mut component) = world.get_component_mut::<D::Component>(entity) else {
        return error(
            &format!("entity has no {}", D::COMPONENT_NAME),
            StatusCode::ComponentNotFound,
        );
    };
    let settings = component.settings_mut();
    settings.min_distance = attenuation.min_distance;
    settings.max_distance = attenuation.max_distance;
    settings.attenuation_model = attenuation.model;
    StatusCode::Ok
}

/// Replaces the source's attenuation with the one a script passed, or records
/// it for the deferred world update when commands are deferred.
fn set_attenuation<D: AudioSourceFfiDomain>(
    entity: FfiEntity,
    min_distance: f32,
    max_distance: f32,
    mode: u8,
    curve: &[FfiAudioAttenuationPoint],
) -> StatusCode {
    let entity = acacia_core::Entity::from(entity);
    let deferred = script_commands::is_deferred();
    let prepared = read_world(|world| {
        if !world.is_alive(entity) {
            return Err(error("entity is not alive", StatusCode::EntityDead));
        }
        let Some(component) = world.get_component::<D::Component>(entity) else {
            return Err(error(
                &format!("entity has no {}", D::COMPONENT_NAME),
                StatusCode::ComponentNotFound,
            ));
        };
        let Some(audio) = world.get_resource::<acacia_audio_device::Audio>() else {
            return Err(error("audio state is unavailable", StatusCode::InternalError));
        };
        let memory = AudioState::of(&audio).memory();
        let (attenuation, storage) =
            crate::device::attenuation::explicit(min_distance, max_distance, mode, curve, &memory)
                .map_err(crate::events::status_from_audio_error)?;
        let curve = deferred
            .then(|| PreparedAttenuation::copy(&attenuation.model, &memory))
            .transpose()
            .map_err(crate::events::status_from_audio_error)?;
        let mut data = script_commands::overlay_get_value::<FfiAudioSource>(entity, D::OVERLAY_KEY)
            .unwrap_or_else(|| source_data(component.settings()));
        data.min_distance = attenuation.min_distance;
        data.max_distance = attenuation.max_distance;
        data.falloff_model = mode;
        Ok((attenuation, storage, data, curve))
    });
    let (attenuation, storage, data, curve) = match prepared {
        Some(Ok(prepared)) => prepared,
        Some(Err(status)) => return status,
        None => return error("no world pointer set", StatusCode::InternalError),
    };
    if let Some(curve) = curve {
        script_commands::overlay_record_value(entity, D::OVERLAY_KEY, data);
        script_commands::overlay_record_value(entity, D::CURVE_KEY, curve);
        script_commands::push_world_command(move |world| {
            let _ = apply::<D>(world, entity, attenuation);
            drop(storage);
        });
        StatusCode::Ok
    } else {
        let status = write_world(|world| apply::<D>(world, entity, attenuation))
            .unwrap_or_else(|| error("no world pointer set", StatusCode::InternalError));
        drop(storage);
        status
    }
}

/// Return the required count, writing all points only if capacity suffices.
/// A null `out` asks for the count alone.
///
/// # Safety
///
/// `out` is null or points to `capacity` writable points.
#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_source2d_get_attenuation_curve(
    entity: FfiEntity,
    out: *mut FfiAudioAttenuationPoint,
    capacity: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // points, as this export's contract states.
        unsafe { read_curve::<super::core::AudioSource2DDomain>(entity, out, capacity) }
    })
}

/// Atomically copy and replace the source attenuation, including deferred calls.
///
/// # Safety
///
/// `curve_ptr` points to `curve_len` readable points, or `curve_len` is 0.
#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_source2d_set_attenuation(
    entity: FfiEntity,
    min_distance: f32,
    max_distance: f32,
    mode: u8,
    curve_ptr: *const FfiAudioAttenuationPoint,
    curve_len: u32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `curve_ptr` as `curve_len` readable points,
        // or a zero length, as this export's contract states.
        let curve = match unsafe { crate::device::attenuation::curve(curve_ptr, curve_len) } {
            Ok(curve) => curve,
            Err(status) => return status,
        };
        set_attenuation::<super::core::AudioSource2DDomain>(entity, min_distance, max_distance, mode, curve)
    })
}

/// Return the required count, writing all points only if capacity suffices.
/// A null `out` asks for the count alone.
///
/// # Safety
///
/// `out` is null or points to `capacity` writable points.
#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_source3d_get_attenuation_curve(
    entity: FfiEntity,
    out: *mut FfiAudioAttenuationPoint,
    capacity: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // points, as this export's contract states.
        unsafe { read_curve::<super::core::AudioSource3DDomain>(entity, out, capacity) }
    })
}

/// Atomically copy and replace the source attenuation, including deferred calls.
///
/// # Safety
///
/// `curve_ptr` points to `curve_len` readable points, or `curve_len` is 0.
#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_source3d_set_attenuation(
    entity: FfiEntity,
    min_distance: f32,
    max_distance: f32,
    mode: u8,
    curve_ptr: *const FfiAudioAttenuationPoint,
    curve_len: u32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `curve_ptr` as `curve_len` readable points,
        // or a zero length, as this export's contract states.
        let curve = match unsafe { crate::device::attenuation::curve(curve_ptr, curve_len) } {
            Ok(curve) => curve,
            Err(status) => return status,
        };
        set_attenuation::<super::core::AudioSource3DDomain>(entity, min_distance, max_distance, mode, curve)
    })
}

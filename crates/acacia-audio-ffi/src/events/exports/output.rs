use crate::ffi_types::FfiAudioSpeakerLayout;
use acacia_core::Vector3;
use acacia_core::engine::ToScript;
use acacia_ffi_abi::{self as abi, ArgError, In, Out};
use acacia_scripting_core::error_buffer::report;
use acacia_scripting_core::{StatusCode, error_buffer::set_last_error, ffi::access::write_world};

use crate::device::voice::with_audio_state_mut;
use crate::events::status_from_audio_error;
use crate::{conversions::channels, value};
use acacia_audio_core::{AudioChannelMixMatrix, AudioError};
use acacia_audio_device::{AudioMixer, AudioState};
use acacia_audio_mixer::{
    backend::AudioBackend, schema::output::AmbisonicOrder, schema::output::AudioObjectConfig,
    schema::output::SecondaryOutputConfig,
};
use acacia_audio_spatial::spatial::spatializer::AudioSpatializer;

fn with_state_and_mixer(update: impl FnOnce(&mut AudioState, &mut AudioMixer) -> Result<(), AudioError>) -> StatusCode {
    let result = write_world(|world| {
        let resources = world.resources();
        let mut audio = resources.borrow_mut::<acacia_audio_device::Audio>()?;
        let mut mixer = resources.borrow_mut::<AudioMixer>()?;
        Some(update(AudioState::of_mut(&mut audio), &mut mixer))
    });
    match result {
        Some(Some(Ok(()))) => StatusCode::Ok,
        Some(Some(Err(error))) => status_from_audio_error(error),
        _ => {
            set_last_error("audio state, mixer, or world not found");
            StatusCode::InternalError
        }
    }
}

/// Open a named output fed from a bus. An empty device uses the backend's
/// default, and backend 255 infers it from the device.
///
/// # Safety
/// `name`, `bus`, and `device` must each point to their length of readable
/// UTF-8 bytes; `device` may be null with a zero length.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_audio_output_open_secondary(
    name: *const u8,
    name_len: i32,
    bus: *const u8,
    bus_len: i32,
    device: *const u8,
    device_len: i32,
    backend: u8,
    volume_db: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let backend = match backend {
            255 => None,
            value => match AudioBackend::try_from(value) {
                Ok(value) => Some(value),
                Err(error) => return status_from_audio_error(error),
            },
        };
        // SAFETY: the caller passes `name`, `bus`, and `device` as readable for
        // their lengths, as this export's contract states.
        let (name, bus, device) = match unsafe {
            (
                value::name("name", abi::utf8(name, name_len)),
                value::name("bus", abi::utf8(bus, bus_len)),
                value::optional_name("device", abi::utf8(device, device_len)),
            )
        } {
            (Ok(name), Ok(bus), Ok(device)) => (name, bus, device),
            (Err(status), _, _) | (_, Err(status), _) | (_, _, Err(status)) => return status,
        };
        let config = SecondaryOutputConfig {
            name: name.to_owned(),
            bus: bus.to_owned(),
            device: device.map(str::to_owned),
            backend,
            volume_db,
        };
        with_state_and_mixer(|state, mixer| state.open_secondary_output(mixer, &config))
    })
}

/// # Safety
/// `name` must point to `name_len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_output_close_secondary(
    name: *const u8,
    name_len: i32,
    closed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if closed.is_null() {
            return report("closed", ArgError::Null { len: None });
        }
        // SAFETY: the caller passes `name` as readable for `name_len` bytes, as
        // this export's contract states.
        let name = match value::name("name", unsafe { abi::utf8(name, name_len) }) {
            Ok(name) => name,
            Err(status) => return status,
        };
        with_audio_state_mut(|state| {
            closed.write(u8::from(state.close_secondary_output(name)));
            Ok(())
        })
    })
}

/// # Safety
/// `name` must point to `name_len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_output_set_secondary_volume(
    name: *const u8,
    name_len: i32,
    volume_db: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `name` as readable for `name_len` bytes, as
        // this export's contract states.
        let name = match value::name("name", unsafe { abi::utf8(name, name_len) }) {
            Ok(name) => name,
            Err(status) => return status,
        };
        with_audio_state_mut(|state| state.set_secondary_output_volume(name, volume_db))
    })
}

/// Rank positioned voices on a bus and fold those over `max_objects` through a
/// fallback, a registered spatializer's name.
///
/// # Safety
///
/// `bus` and `fallback` must point to `bus_len` and `fallback_len` readable
/// UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_output_set_objects(
    bus: *const u8,
    bus_len: i32,
    max_objects: u32,
    fallback: *const u8,
    fallback_len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `bus` as readable for `bus_len` bytes, as
        // this export's contract states.
        let bus = match value::name("bus", unsafe { abi::utf8(bus, bus_len) }) {
            Ok(bus) => bus,
            Err(status) => return status,
        };
        // SAFETY: the caller passes `fallback` as readable for `fallback_len`
        // bytes, as this export's contract states.
        let fallback = match value::name("fallback", unsafe { abi::utf8(fallback, fallback_len) }) {
            Ok(fallback) => fallback,
            Err(status) => return status,
        };
        let config = AudioObjectConfig {
            bus: bus.to_owned(),
            max_objects,
            fallback: AudioSpatializer::new(fallback),
        };
        with_state_and_mixer(|state, mixer| state.set_audio_objects(mixer, &config))
    })
}

/// Stop ranking. The next update returns every folded voice.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_output_clear_objects() -> StatusCode {
    acacia_ffi_abi::guard(|| {
        with_audio_state_mut(|state| {
            state.clear_audio_objects();
            Ok(())
        })
    })
}

/// The voices kept as objects and folded by the last update.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_output_object_counts(objects: Out<'_, u32>, folded: Out<'_, u32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if objects.is_null() {
            return report("objects", ArgError::Null { len: None });
        }
        if folded.is_null() {
            return report("folded", ArgError::Null { len: None });
        }
        let counts = crate::read_audio(|state| {
            (
                state.audio_objects().len() as u32,
                state.folded_audio_objects().count() as u32,
            )
        });
        match counts {
            Ok((kept, dropped)) => {
                objects.write(kept);
                folded.write(dropped);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Move a device with the envelope of a bus: each motor runs at the level times
/// its gain, clamped to 0 to 1. The host drives providers once a frame.
///
/// # Safety
///
/// `bus` must point to `bus_len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_output_start_haptic(
    bus: *const u8,
    bus_len: i32,
    device: u32,
    low_gain: f32,
    high_gain: f32,
    attack_ms: f32,
    release_ms: f32,
    hop_size: u32,
    mode: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `bus` as readable for `bus_len` bytes, as
        // this export's contract states.
        let bus = match value::name("bus", unsafe { abi::utf8(bus, bus_len) }) {
            Ok(bus) => bus,
            Err(status) => return status,
        };
        let envelope = match crate::device::envelope::options(attack_ms, release_ms, hop_size, mode) {
            Ok(envelope) => envelope,
            Err(status) => return status,
        };
        with_state_and_mixer(|state, mixer| state.start_haptic_bus(mixer, bus, device, low_gain, high_gain, &envelope))
    })
}

/// Stop driving from a bus, writing whether it drove a device. The next drive
/// stops the device.
///
/// # Safety
///
/// `bus` must point to `bus_len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_output_stop_haptic(
    bus: *const u8,
    bus_len: i32,
    stopped: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if stopped.is_null() {
            return report("stopped", ArgError::Null { len: None });
        }
        // SAFETY: the caller passes `bus` as readable for `bus_len` bytes, as
        // this export's contract states.
        let bus = match value::name("bus", unsafe { abi::utf8(bus, bus_len) }) {
            Ok(bus) => bus,
            Err(status) => return status,
        };
        with_state_and_mixer(|state, mixer| {
            stopped.write(u8::from(state.stop_haptic_bus(mixer, bus)?));
            Ok(())
        })
    })
}

/// Copies the matrix gains into the caller's buffer, or writes nothing.
///
/// # Safety
///
/// `gains` is null or points to `count` writable floats.
unsafe fn write_soundfield_matrix(
    result: Result<AudioChannelMixMatrix, AudioError>,
    gains: *mut f32,
    count: u32,
) -> StatusCode {
    let matrix = match result {
        Ok(matrix) => matrix,
        Err(error) => return status_from_audio_error(error),
    };
    if count as usize != matrix.gains().len() {
        return value::invalid("soundfield matrix output has the wrong gain count");
    }
    // SAFETY: the caller's contract makes `gains` `count` writable floats
    // that nothing else touches during this call.
    let gains = match unsafe { abi::out_slice(gains, count) } {
        Ok(gains) => gains,
        Err(err) => return report("gains", err),
    };
    let _ = abi::copy_exact(gains, matrix.gains());
    StatusCode::Ok
}

/// Encode mono at a direction in the Ambisonics axes, X forward, Y left, Z up,
/// as ACN channels with SN3D normalization.
///
/// # Safety
///
/// `gains` is null or points to `count` writable floats.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_output_soundfield_encoding_matrix(
    order: u8,
    x: f32,
    y: f32,
    z: f32,
    gains: *mut f32,
    count: u32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let matrix = AmbisonicOrder::new(order).and_then(|order| order.encoding_matrix(Vector3::new(x, y, z)));
        // SAFETY: the caller's contract covers `gains`.
        unsafe { write_soundfield_matrix(matrix, gains, count) }
    })
}

/// Decode an ACN/SN3D soundfield to named speakers, with the field actively
/// rotated in the Ambisonics axes. The identity quaternion leaves it as it is.
///
/// # Safety
///
/// `gains` is null or points to `count` writable floats.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_audio_output_soundfield_decoding_matrix(
    order: u8,
    layout: In<'_, FfiAudioSpeakerLayout>,
    x: f32,
    y: f32,
    z: f32,
    w: f32,
    gains: *mut f32,
    count: u32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let layout = match channels::layout("layout", layout) {
            Ok(layout) => layout,
            Err(status) => return status,
        };
        let rotation = glam::Quat::from_xyzw(x, y, z, w);
        let matrix =
            AmbisonicOrder::new(order).and_then(|order| order.rotated_decoding_matrix(&layout, rotation.to_script()));
        // SAFETY: the caller's contract covers `gains`.
        unsafe { write_soundfield_matrix(matrix, gains, count) }
    })
}

#[cfg(test)]
#[path = "../../tests/events/output_ffi.rs"]
pub(crate) mod tests;

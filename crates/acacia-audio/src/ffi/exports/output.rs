use acacia_scripting_core::abi;
use acacia_scripting_core::{StatusCode, error_buffer::set_last_error, ffi::access::write_world};

use crate::ffi::voice::with_audio_state_mut;
use crate::ffi::{status_from_audio_error, value};
use crate::{AudioBackend, AudioError, AudioMixer, AudioState, SecondaryOutputConfig};

fn with_state_and_mixer(
    update: impl FnOnce(&mut AudioState, &mut AudioMixer) -> Result<(), AudioError>,
) -> StatusCode {
    let result = write_world(|world| {
        let resources = world.resources();
        let mut state = resources.borrow_mut::<AudioState>()?;
        let mut mixer = resources.borrow_mut::<AudioMixer>()?;
        Some(update(&mut state, &mut mixer))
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
}

/// # Safety
/// `name` must point to `name_len` readable UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_output_close_secondary(
    name: *const u8,
    name_len: i32,
) -> StatusCode {
    // SAFETY: the caller passes `name` as readable for `name_len` bytes, as
    // this export's contract states.
    let name = match value::name("name", unsafe { abi::utf8(name, name_len) }) {
        Ok(name) => name,
        Err(status) => return status,
    };
    with_audio_state_mut(|state| {
        if state.close_secondary_output(name) {
            Ok(())
        } else {
            Err(AudioError::InvalidParameter {
                name: "name",
                reason: "no secondary output has this name",
            })
        }
    })
}

/// # Safety
/// `name` must point to `name_len` readable UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_output_set_secondary_volume(
    name: *const u8,
    name_len: i32,
    volume_db: f32,
) -> StatusCode {
    // SAFETY: the caller passes `name` as readable for `name_len` bytes, as
    // this export's contract states.
    let name = match value::name("name", unsafe { abi::utf8(name, name_len) }) {
        Ok(name) => name,
        Err(status) => return status,
    };
    with_audio_state_mut(|state| state.set_secondary_output_volume(name, volume_db))
}

macro_rules! with_output_exports {
    ($($exports:tt)*) => {
        use output::{
            acacia_audio_output_close_secondary, acacia_audio_output_open_secondary,
            acacia_audio_output_set_secondary_volume,
        };
        synth::with_synth_exports! {
            acacia_audio_output_close_secondary,
            acacia_audio_output_open_secondary,
            acacia_audio_output_set_secondary_volume,
            $($exports)*
        }
    };
}
pub(super) use with_output_exports;

#[cfg(test)]
#[path = "../../tests/output_ffi.rs"]
mod tests;

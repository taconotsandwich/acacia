use std::collections::BTreeMap;

use acacia_scripting_core::abi::{self, ArgError, Out};
use acacia_scripting_core::error_buffer::report;
use acacia_scripting_core::{StatusCode, ffi::access::write_world, handle_ids::alloc_handle};

use super::{status_from_audio_error, value};
use acacia_audio_device::AudioState;
use acacia_audio_midi_io::{MidiInput, MidiOutput, MidiPortInfo};

pub mod input;

#[cfg(not(target_arch = "wasm32"))]
pub mod native;

pub mod output;

pub mod snapshot;

#[cfg(target_arch = "wasm32")]
mod web;
pub use input::{
    acacia_audio_midi_input_next_bytes, acacia_audio_midi_input_open, acacia_audio_midi_input_read,
    acacia_audio_midi_input_status,
};
#[cfg(not(target_arch = "wasm32"))]
use native::Store;
pub use output::{
    acacia_audio_midi_output_cancel, acacia_audio_midi_output_clear, acacia_audio_midi_output_open,
    acacia_audio_midi_output_schedule, acacia_audio_midi_output_send, acacia_audio_midi_output_status,
};
pub(crate) use snapshot::Snapshot;
pub use snapshot::{
    acacia_audio_midi_access_error, acacia_audio_midi_access_snapshot, acacia_audio_midi_port_text,
    acacia_audio_midi_ports_snapshot, acacia_audio_midi_request_access,
};
#[cfg(target_arch = "wasm32")]
use web::Store;
pub(crate) enum Device {
    Input(MidiInput, Option<String>),
    Output(MidiOutput, Option<String>),
}

impl Device {
    fn port(&self) -> &MidiPortInfo {
        match self {
            Self::Input(input, _) => input.port(),
            Self::Output(output, _) => output.port(),
        }
    }
    fn error(&self) -> Option<&str> {
        match self {
            Self::Input(_, error) | Self::Output(_, error) => error.as_deref(),
        }
    }
}

type Devices = BTreeMap<u64, Device>;
impl acacia_ecs::Resource for Store {}

fn register(
    create: impl FnOnce(&AudioState) -> Result<Device, acacia_audio_core::AudioError>,
) -> Result<u64, StatusCode> {
    write_world(|world| {
        if world.get_resource::<Store>().is_none() {
            world.insert_resource(Store::new()?);
        }
        let resources = world.resources();
        let audio = resources
            .borrow::<AudioState>()
            .ok_or_else(|| value::invalid("audio state not found"))?;
        let mut store = resources
            .borrow_mut::<Store>()
            .ok_or_else(|| value::invalid("MIDI device registry not found"))?;
        store.with(|devices| {
            if devices.len() >= 4096 {
                return Err(value::invalid("release unused MIDI device handles before opening more"));
            }
            let device = create(&audio).map_err(status_from_audio_error)?;
            let id = alloc_handle();
            devices.insert(id, device);
            Ok(id)
        })
    })
    .ok_or_else(|| value::invalid("audio world not found"))?
}
pub(crate) fn registry<T>(f: impl FnOnce(&mut Devices) -> Result<T, StatusCode>) -> Result<T, StatusCode> {
    write_world(|world| {
        world
            .get_resource_mut::<Store>()
            .ok_or_else(|| value::invalid("MIDI device registry not found"))?
            .with(f)
    })
    .ok_or_else(|| value::invalid("audio world not found"))?
}
pub(crate) fn device<T>(id: u64, f: impl FnOnce(&mut Device) -> Result<T, StatusCode>) -> Result<T, StatusCode> {
    registry(|devices| {
        f(devices
            .get_mut(&id)
            .ok_or_else(|| value::invalid("unknown MIDI device handle in this world"))?)
    })
}

/// Field 0 is the immutable port ID, 1 its name, and 2 the error retained by
/// the most recent status call. Reading field 2 never samples live status.
/// Returns the text's UTF-8 byte count, or -1 on error; a null `out` is a size
/// query.
///
/// # Safety
/// A non-null `out` must hold `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_midi_device_text(id: u64, field: u8, out: *mut u8, capacity: i32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = unsafe { abi::query_out_slice(out, capacity) };
        device(id, |device| {
            let text = match field {
                0 => &device.port().id,
                1 => &device.port().name,
                2 => device.error().unwrap_or(""),
                _ => return Err(value::invalid("unknown MIDI device text field")),
            };
            Ok(value::copy_text(text, out))
        })
        .unwrap_or(-1)
    })
}

/// Close the port while retaining status and already buffered input messages.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_device_close(id: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        device(id, |device| {
            match device {
                Device::Input(input, _) => input.close(),
                Device::Output(output, _) => output.close(),
            }
            Ok(())
        })
        .err()
        .unwrap_or(StatusCode::Ok)
    })
}

/// Release a connection. Dropping its owning world also releases it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_device_release(id: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // Drop outside the world/resource borrow; native output joins its worker.
        registry(|devices| {
            devices
                .remove(&id)
                .ok_or_else(|| value::invalid("unknown MIDI device handle in this world"))
        })
        .map_or_else(|status| status, |_| StatusCode::Ok)
    })
}

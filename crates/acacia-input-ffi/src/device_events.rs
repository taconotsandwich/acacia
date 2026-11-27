use crate::ffi_types::FfiInputDeviceEvent;
use acacia_input::{InputProvider, InputResource};
use acacia_scripting_core::abi::{Out, copy_exact, query_out_slice};
use acacia_scripting_core::ffi::access::write_resource;
use acacia_scripting_core::report;

struct DeviceEvent {
    device: u32,
    layout: String,
    name: String,
    platform_user: u64,
    control: u32,
    kind: u8,
}

fn events(input: &InputResource) -> Vec<DeviceEvent> {
    let mut events = Vec::new();
    for change in &input.pending_device_disconnected {
        events.push(DeviceEvent {
            device: change.device_id.0,
            layout: change.device_type.clone(),
            name: change.device_name.clone(),
            platform_user: change.platform_user.map_or(0, |user| user.value()),
            control: 0,
            kind: 1,
        });
    }
    for change in &input.pending_device_connected {
        events.push(DeviceEvent {
            device: change.device_id.0,
            layout: change.device_type.clone(),
            name: change.device_name.clone(),
            platform_user: change.platform_user.map_or(0, |user| user.value()),
            control: 0,
            kind: 0,
        });
    }
    for use_event in &input.pending_unpaired_device_uses {
        if let Some(device) = input
            .providers
            .devices()
            .iter()
            .find(|device| device.id == use_event.device)
        {
            events.push(DeviceEvent {
                device: device.id.0,
                layout: device.layout.to_string(),
                name: device.name.clone(),
                platform_user: device.platform_user.map_or(0, |user| user.value()),
                control: use_event.control.0 + 1,
                kind: 2,
            });
        }
    }
    events
}

/// Copies the current poll's device events and consumes them only on a successful copy.
/// # Safety
/// `out_ptr` is null or points to `out_capacity` writable events, and
/// `utf8_ptr` is null or points to `utf8_capacity` writable bytes.
///
/// A negative `out_capacity` or `utf8_capacity`, or a misaligned `out_ptr` with
/// a nonzero `out_capacity`, is refused with the last error set; a null
/// `out_ptr` or `utf8_ptr` is a size query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_drain_device_events(
    out_ptr: *mut FfiInputDeviceEvent,
    out_capacity: i32,
    utf8_ptr: *mut u8,
    utf8_capacity: i32,
    mut out_utf8_required: Out<'_, i32>,
) -> i32 {
    out_utf8_required.reborrow().write(0);
    // SAFETY: C# passes `out_ptr` as `out_capacity` writable events, or null to query the count.
    let out = match unsafe { query_out_slice(out_ptr, out_capacity) } {
        Ok(out) => out,
        Err(err) => {
            report("out_ptr", err);
            return 0;
        }
    };
    // SAFETY: C# passes `utf8_ptr` as `utf8_capacity` writable bytes, or null to query the size.
    let utf8 = match unsafe { query_out_slice(utf8_ptr, utf8_capacity) } {
        Ok(utf8) => utf8,
        Err(err) => {
            report("utf8_ptr", err);
            return 0;
        }
    };
    write_resource::<InputResource, _>(|input| {
        let events = events(input);
        let Ok(count) = i32::try_from(events.len()) else {
            return 0;
        };
        let names: String = events.iter().map(|event| event.name.as_str()).collect();
        let Ok(required) = i32::try_from(names.len()) else {
            return 0;
        };
        out_utf8_required.write(required);
        if count == 0
            || out.len() < events.len()
            || !copy_exact(utf8, names.as_bytes()).is_complete()
        {
            return count;
        }
        let mut offset = 0usize;
        for (slot, event) in out.iter_mut().zip(&events) {
            let layout_id = if input.layouts().get(&event.layout).is_some() {
                input.interner.intern(&event.layout) + 1
            } else {
                0
            };
            slot.write(FfiInputDeviceEvent {
                device_id: event.device,
                layout_id,
                platform_user: event.platform_user,
                control_id: event.control,
                kind: event.kind,
                name_offset: offset as i32,
                name_len: event.name.len() as i32,
            });
            offset += event.name.len();
        }
        input.pending_device_connected.clear();
        input.pending_device_disconnected.clear();
        input.pending_unpaired_device_uses.clear();
        count
    })
    .unwrap_or(0)
}

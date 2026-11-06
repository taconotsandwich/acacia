use acacia_input::{InputProvider, InputResource};
use acacia_scripting_core::FfiInputDeviceEvent;
use acacia_scripting_core::ffi::access::write_resource;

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
/// Output pointers are null or writable for their capacities. `out_utf8_required`
/// is null or points to a writable i32.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_drain_device_events(
    out_ptr: *mut FfiInputDeviceEvent,
    out_capacity: i32,
    utf8_ptr: *mut u8,
    utf8_capacity: i32,
    out_utf8_required: *mut i32,
) -> i32 {
    if !out_utf8_required.is_null() {
        unsafe { *out_utf8_required = 0 };
    }
    if out_capacity < 0 || utf8_capacity < 0 {
        return 0;
    }
    write_resource::<InputResource, _>(|input| {
        let events = events(input);
        let Ok(count) = i32::try_from(events.len()) else {
            return 0;
        };
        let Some(required) = events
            .iter()
            .try_fold(0usize, |sum, event| sum.checked_add(event.name.len()))
            .and_then(|size| i32::try_from(size).ok())
        else {
            return 0;
        };
        if !out_utf8_required.is_null() {
            unsafe { *out_utf8_required = required };
        }
        if count == 0
            || out_ptr.is_null()
            || out_capacity < count
            || utf8_capacity < required
            || (required > 0 && utf8_ptr.is_null())
        {
            return count;
        }
        let mut offset = 0usize;
        for (index, event) in events.iter().enumerate() {
            let layout_id = if input.layouts().get(&event.layout).is_some() {
                input.interner.intern(&event.layout) + 1
            } else {
                0
            };
            if !event.name.is_empty() {
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        event.name.as_ptr(),
                        utf8_ptr.add(offset),
                        event.name.len(),
                    )
                };
            }
            unsafe {
                *out_ptr.add(index) = FfiInputDeviceEvent {
                    device_id: event.device,
                    layout_id,
                    platform_user: event.platform_user,
                    control_id: event.control,
                    kind: event.kind,
                    name_offset: offset as i32,
                    name_len: event.name.len() as i32,
                };
            }
            offset += event.name.len();
        }
        input.pending_device_connected.clear();
        input.pending_device_disconnected.clear();
        input.pending_unpaired_device_uses.clear();
        count
    })
    .unwrap_or(0)
}

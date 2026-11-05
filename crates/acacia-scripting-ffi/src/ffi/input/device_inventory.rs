use super::helpers::write_str_to_buffer;
use acacia_input::{DeviceId, InputProvider, InputResource};
use acacia_scripting_core::ffi::access::read_world as with_world;

// ---------------------------------------------------------------------------
// System queries
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_device_count() -> i32 {
    with_world(|world| {
        let input = world.resource::<InputResource>();
        input.providers.devices().len() as i32
    })
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_device_id(index: i32) -> u32 {
    if index < 0 {
        return u32::MAX;
    }
    with_world(|world| {
        let input = world.resource::<InputResource>();
        input
            .providers
            .devices()
            .get(index as usize)
            .map(|device| device.id.0)
            .unwrap_or(u32::MAX)
    })
    .unwrap_or(u32::MAX)
}

/// # Safety
/// `out_ptr` must point to a writable buffer of at least `out_capacity` bytes, or be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_device_type(
    device_id: u32,
    out_ptr: *mut u8,
    out_capacity: i32,
) -> i32 {
    if out_capacity < 0 {
        return 0;
    }
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let Some(device) = input
            .providers
            .devices()
            .iter()
            .find(|device| device.id == DeviceId(device_id))
        else {
            return 0;
        };
        unsafe { write_str_to_buffer(&device.layout, out_ptr, out_capacity) }
    })
    .unwrap_or(0)
}

/// # Safety
/// `out_ptr` must point to a writable buffer of at least `out_capacity` bytes, or be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_device_name(
    device_id: u32,
    out_ptr: *mut u8,
    out_capacity: i32,
) -> i32 {
    if out_capacity < 0 {
        return 0;
    }
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let Some(device) = input
            .providers
            .devices()
            .iter()
            .find(|device| device.id == DeviceId(device_id))
        else {
            return 0;
        };
        unsafe { write_str_to_buffer(&device.name, out_ptr, out_capacity) }
    })
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_device_control_count(device_id: u32) -> i32 {
    with_world(|world| {
        let input = world.resource::<InputResource>();
        input
            .providers
            .devices()
            .iter()
            .find(|device| device.id == DeviceId(device_id))
            .map(|device| device.controls.len() as i32)
            .unwrap_or(0)
    })
    .unwrap_or(0)
}

/// # Safety
/// `out_ptr` must point to a writable buffer of at least `out_capacity` bytes, or be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_device_control_name(
    device_id: u32,
    control_index: i32,
    out_ptr: *mut u8,
    out_capacity: i32,
) -> i32 {
    if control_index < 0 || out_capacity < 0 {
        return 0;
    }
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let Some(device) = input
            .providers
            .devices()
            .iter()
            .find(|device| device.id == DeviceId(device_id))
        else {
            return 0;
        };
        let Some(control) = device.controls.get(control_index as usize) else {
            return 0;
        };
        unsafe { write_str_to_buffer(&control.name, out_ptr, out_capacity) }
    })
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_device_control_value_kind(device_id: u32, control_index: i32) -> u8 {
    if control_index < 0 {
        return 0;
    }
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let Some(device) = input
            .providers
            .devices()
            .iter()
            .find(|device| device.id == DeviceId(device_id))
        else {
            return 0;
        };
        device
            .controls
            .get(control_index as usize)
            .map(|control| control.value_type.ffi_kind())
            .unwrap_or(0)
    })
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_device_control_binding_kind(
    device_id: u32,
    control_index: i32,
) -> u8 {
    if control_index < 0 {
        return 0;
    }
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let Some(device) = input
            .providers
            .devices()
            .iter()
            .find(|device| device.id == DeviceId(device_id))
        else {
            return 0;
        };
        device
            .controls
            .get(control_index as usize)
            .map(|control| control.binding_kind.ffi_kind())
            .unwrap_or(0)
    })
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_device_control_value_type_id(
    device_id: u32,
    control_index: i32,
) -> u64 {
    if control_index < 0 {
        return 0;
    }
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let Some(device) = input
            .providers
            .devices()
            .iter()
            .find(|device| device.id == DeviceId(device_id))
        else {
            return 0;
        };
        device
            .controls
            .get(control_index as usize)
            .map(|control| control.value_type.type_id())
            .unwrap_or(0)
    })
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_device_control_value_schema_hash(
    device_id: u32,
    control_index: i32,
) -> u64 {
    if control_index < 0 {
        return 0;
    }
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let Some(device) = input
            .providers
            .devices()
            .iter()
            .find(|device| device.id == DeviceId(device_id))
        else {
            return 0;
        };
        device
            .controls
            .get(control_index as usize)
            .map(|control| {
                input
                    .action_maps
                    .value_type_schema_hash(&control.value_type)
            })
            .unwrap_or(0)
    })
    .unwrap_or(0)
}

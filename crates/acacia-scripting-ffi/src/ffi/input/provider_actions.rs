use super::helpers::write_str_to_buffer;
use super::provider_state::{Providers, lock};
use acacia_input::{
    ActionId, ActionValue, DeviceId, InputResolution, InputResource, ProviderActionEvent,
};
use acacia_scripting_core::abi::{In, Out, required};
use acacia_scripting_core::ffi::access::{read_resource, read_world, write_resource};
use acacia_scripting_core::{FfiControlValue, StatusCode, report};

/// # Safety
/// `payload` points to the value's payload_len bytes, if nonzero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_provider_write_action(
    context: u64,
    user: i32,
    action: u64,
    value: In<'_, FfiControlValue>,
    payload: *const u8,
) -> StatusCode {
    let value = match required(value) {
        Ok(value) => value,
        Err(err) => return report("value", err),
    };
    let Some(decoded) = (unsafe { decode_value(value, payload) }) else {
        return StatusCode::InvalidArgument;
    };
    read_world(|world| {
        let Some(providers) = world.get_resource::<Providers>() else {
            return StatusCode::InvalidHandle;
        };
        let Some(session) = providers.contexts.get(&context) else {
            return StatusCode::InvalidHandle;
        };
        let Some(input) = world.get_resource::<InputResource>() else {
            return StatusCode::InvalidHandle;
        };
        let Some(user) = u32::try_from(user)
            .ok()
            .and_then(|user| input.user_at(user))
        else {
            return StatusCode::InvalidHandle;
        };
        let devices = session
            .devices
            .keys()
            .copied()
            .map(DeviceId)
            .filter(|id| input.device_is_eligible(user, *id))
            .collect::<Vec<_>>();
        if devices.is_empty() {
            return StatusCode::InvalidHandle;
        }
        let action = ActionId(action);
        let Some(expected) = input.action_maps.action_value_type(action) else {
            return StatusCode::InvalidArgument;
        };
        if expected.ffi_kind() != value.value_type
            || !input.action_maps.validate_action_value(expected, &decoded)
        {
            return StatusCode::InvalidArgument;
        }
        let mut state = lock(&session.state);
        if state.closed || state.resolution != InputResolution::Actions {
            return StatusCode::InvalidHandle;
        }
        state.actions.push(ProviderActionEvent {
            user,
            action,
            value: decoded,
            devices,
        });
        StatusCode::Ok
    })
    .unwrap_or(StatusCode::InternalError)
}

/// # Safety
/// Payload points to payload_len readable bytes when the value is custom.
pub(super) unsafe fn decode_value(
    value: &FfiControlValue,
    payload: *const u8,
) -> Option<ActionValue> {
    let values = [
        value.value_f0,
        value.value_f1,
        value.value_f2,
        value.value_f3,
        value.value_f4,
        value.value_f5,
        value.value_f6,
    ];
    if !values.iter().all(|value| value.is_finite()) {
        return None;
    }
    let [x, y, z, a, b, c, d] = values;
    Some(match value.value_type {
        1 if x == 0.0 || x == 1.0 => ActionValue::Bool(x != 0.0),
        2 => ActionValue::Axis(x),
        3 => ActionValue::Vector2([x, y]),
        4 => ActionValue::Vector3([x, y, z]),
        5 => ActionValue::Quaternion([x, y, z, a]),
        6 => ActionValue::Pose {
            position: [x, y, z],
            rotation: [a, b, c, d],
        },
        255 if value.custom_type_id != 0
            && value.custom_schema_hash != 0
            && value.custom_actuated <= 1 =>
        {
            let length = usize::try_from(value.payload_len).ok()?;
            if length > 0 && payload.is_null() {
                return None;
            }
            let bytes = if length == 0 {
                Vec::new()
            } else {
                unsafe { std::slice::from_raw_parts(payload, length) }.to_vec()
            };
            ActionValue::custom_with_actuation(
                value.custom_type_id,
                value.custom_schema_hash,
                value.custom_actuated != 0,
                f32::from(value.custom_actuated),
                bytes,
            )
        }
        _ => return None,
    })
}

/// # Safety
/// A non-null `out_maps` is writable for `capacity` ids. A null user output
/// peeks; a complete copy consumes only this managed notification.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_provider_take_maps(
    context: u64,
    out_user: Out<'_, i32>,
    out_maps: *mut u64,
    capacity: i32,
) -> i32 {
    read_resource::<Providers, _>(|providers| {
        let Some(session) = providers.contexts.get(&context) else {
            return -1;
        };
        let mut state = lock(&session.state);
        let Some((user, maps)) = state.maps.front() else {
            return -1;
        };
        let count = maps.len() as i32;
        let Some(out_user) = out_user else {
            return count;
        };
        if capacity < count || (count > 0 && out_maps.is_null()) {
            return count;
        }
        out_user.write(
            user.index()
                .and_then(|index| i32::try_from(index).ok())
                .unwrap_or(-1),
        );
        unsafe {
            for (index, map) in maps.iter().enumerate() {
                out_maps.add(index).write(map.0);
            }
        }
        state.maps.pop_front();
        count
    })
    .unwrap_or(-1)
}

/// # Safety
/// A non-null buffer is writable for capacity bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_provider_map_name(
    map: u64,
    buffer: *mut u8,
    capacity: i32,
) -> i32 {
    read_resource::<InputResource, _>(|input| {
        input
            .action_maps
            .maps
            .values()
            .find(|entry| entry.map_id.0 == map)
            .map_or(0, |entry| unsafe {
                write_str_to_buffer(&entry.name, buffer, capacity)
            })
    })
    .unwrap_or(0)
}

/// The panel opens after releasing the world borrow.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_open_binding_panel(user: i32, out_opened: Out<'_, u8>) -> StatusCode {
    let out_opened = match required(out_opened) {
        Ok(out) => out,
        Err(err) => return report("out_opened", err),
    };
    let prepared = write_resource::<InputResource, _>(|input| {
        let user = u32::try_from(user)
            .ok()
            .and_then(|user| input.user_at(user))?;
        input.binding_panel(user).ok()
    });
    let Ok(Some(panel)) = prepared else {
        return StatusCode::InvalidHandle;
    };
    let opened = panel.is_some_and(acacia_input::provider::InputBindingPanel::open);
    out_opened.write(u8::from(opened));
    StatusCode::Ok
}

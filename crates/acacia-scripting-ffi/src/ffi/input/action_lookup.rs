use super::common::{
    action_id_from_ffi, action_id_to_ffi, lookup_action, lookup_action_value_type,
};
use super::helpers::decode_str;
use acacia_input::InputResource;
use acacia_scripting_core::ffi::access::read_world as with_world;

// ---------------------------------------------------------------------------
// Action lookup
// ---------------------------------------------------------------------------

/// # Safety
/// `name_ptr` must point to valid UTF-8 bytes of length `name_len`, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_find_action(name_ptr: *const u8, name_len: i32) -> u64 {
    let Some(name) = (unsafe { decode_str(name_ptr, name_len) }) else {
        return 0;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        match lookup_action(&input, name) {
            Some(id) => action_id_to_ffi(id),
            None => 0,
        }
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn acacia_input_action_value_kind(action_id: u64) -> u8 {
    let Some(action_id) = action_id_from_ffi(action_id) else {
        return 0;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        lookup_action_value_type(&input, action_id)
            .map(|value_type| value_type.ffi_kind())
            .unwrap_or(0)
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn acacia_input_action_value_type_id(action_id: u64) -> u64 {
    let Some(action_id) = action_id_from_ffi(action_id) else {
        return 0;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        lookup_action_value_type(&input, action_id)
            .map(|value_type| value_type.type_id())
            .unwrap_or(0)
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn acacia_input_action_value_schema_hash(action_id: u64) -> u64 {
    let Some(action_id) = action_id_from_ffi(action_id) else {
        return 0;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        input.action_maps.action_value_schema_hash(action_id)
    })
    .unwrap_or(0)
}

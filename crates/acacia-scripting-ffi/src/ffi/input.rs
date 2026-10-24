mod provider_layouts;
pub use provider_layouts::*;
mod provider_actions;
mod provider_session;
pub use provider_actions::*;
mod provider_state;
mod provider_writes;
mod providers;
pub use provider_writes::*;
pub use providers::*;
mod common;
mod helpers;

mod action_lookup;

pub use action_lookup::{
    acacia_input_action_value_kind, acacia_input_action_value_schema_hash,
    acacia_input_action_value_type_id, acacia_input_find_action,
};

mod action_state;

pub use action_state::{
    acacia_input_get_value, acacia_input_get_value_bool, acacia_input_get_value_custom,
    acacia_input_get_value_tagged, acacia_input_get_value_vec2, acacia_input_is_pressed,
    acacia_input_was_performed, acacia_input_was_pressed, acacia_input_was_released,
};

mod action_history;

pub use action_history::{
    acacia_input_get_phase, acacia_input_phase_duration, acacia_input_press_count,
    acacia_input_read_history, acacia_input_read_history_with_payloads,
    acacia_input_read_trace_with_payloads, acacia_input_was_performed_within,
    acacia_input_was_released_within,
};

mod control_reads;

pub use control_reads::{acacia_input_read_control, acacia_input_read_control_custom};

mod device_inventory;

pub use device_inventory::{
    acacia_input_device_control_binding_kind, acacia_input_device_control_count,
    acacia_input_device_control_name, acacia_input_device_control_value_kind,
    acacia_input_device_control_value_schema_hash, acacia_input_device_control_value_type_id,
    acacia_input_device_count, acacia_input_device_id, acacia_input_device_name,
    acacia_input_device_type,
};

mod platform_users;

pub use platform_users::{acacia_input_device_platform_user, acacia_input_user_platform_user};

mod schemes;

pub use schemes::{
    acacia_input_active_scheme, acacia_input_drain_scheme_changes, acacia_input_set_scheme,
};

mod system;

pub use system::{
    acacia_input_get_frame_delta, acacia_input_get_frame_number, acacia_input_has_keyboard,
    acacia_input_has_mouse,
};

mod contexts;

pub use contexts::{
    acacia_input_context_is_active, acacia_input_pop_context, acacia_input_pop_session_contexts,
    acacia_input_push_context,
};

mod test_world;

pub use test_world::{
    acacia_input_test_world_advance_frame, acacia_input_test_world_declare_scheme,
    acacia_input_test_world_hold_keys, acacia_input_test_world_inject_button,
    acacia_input_test_world_install, acacia_input_test_world_load_actions,
    acacia_input_test_world_step_fixed, acacia_input_test_world_text,
    acacia_input_test_world_uninstall,
};

mod events;

pub use events::{acacia_input_drain_events, acacia_input_drain_events_with_payloads};

mod raw_keyboard;

pub use raw_keyboard::{
    acacia_input_keyboard_is_down, acacia_input_keyboard_is_held, acacia_input_keyboard_is_up,
    acacia_input_keyboard_text, acacia_input_test_key_name,
};

mod raw_mouse;

pub use raw_mouse::{
    acacia_input_mouse_delta, acacia_input_mouse_is_down, acacia_input_mouse_is_held,
    acacia_input_mouse_is_up, acacia_input_mouse_locked, acacia_input_mouse_position,
    acacia_input_mouse_scroll_delta, acacia_input_mouse_visible,
};

mod cursor;

pub use cursor::acacia_cursor_set_custom;

mod text;

pub use text::{
    acacia_input_text_composition, acacia_input_text_session_begin, acacia_input_text_session_end,
    acacia_input_text_session_set_candidate_area, acacia_input_text_sessions_end,
};

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "../tests/ffi/input/mod.rs"]
mod tests;

mod user_access;

mod users;
pub use users::*;

mod fixed;
pub use fixed::{
    acacia_input_fixed_reader_create, acacia_input_fixed_reader_release,
    acacia_input_fixed_reader_sample,
};

mod names;
pub use names::*;
mod device_reads;
pub use device_reads::*;
mod test_devices;
pub use test_devices::acacia_input_test_world_device_frame;

mod device_events;
pub use device_events::acacia_input_drain_device_events;

mod bindings;
pub use bindings::*;

mod binding_overrides;
pub use binding_overrides::*;

mod rebinding;
pub use rebinding::*;

mod binding_display;
pub use binding_display::*;

mod haptics;
pub use haptics::*;
mod test_haptics;
pub use test_haptics::acacia_input_test_world_haptics;

mod touch;
pub use touch::*;

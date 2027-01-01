// Keep one signature per export in both builds. Disabled exports report the
// same switch through the error buffer and return the ABI's failure value.
macro_rules! with_input_maps {
    (($($argument:ident),*), $failure:expr, $enabled:block) => {{
        #[cfg(feature = "input-maps")]
        $enabled
        #[cfg(not(feature = "input-maps"))]
        {
            let _ = ($($argument,)*);
            crate::input_maps_unavailable($failure)
        }
    }};
}
use with_input_maps;

#[cfg(not(feature = "input-maps"))]
fn input_maps_unavailable<T>(failure: T) -> T {
    acacia_scripting_core::error_buffer::set_last_error("input action maps require [build.features] input_maps");
    failure
}

mod provider_layouts;
pub use provider_layouts::acacia_input_provider_layouts;
mod provider_actions;
mod provider_session;
pub use provider_actions::{
    acacia_input_open_binding_panel, acacia_input_provider_map_name, acacia_input_provider_take_maps,
    acacia_input_provider_write_action,
};
mod provider_state;
mod provider_writes;
mod providers;
pub use provider_writes::{acacia_input_provider_display, acacia_input_provider_usage, acacia_input_provider_write};
pub use providers::{
    acacia_input_provider_add_device, acacia_input_provider_close, acacia_input_provider_create,
    acacia_input_provider_remove_device, acacia_input_provider_take_rumble, acacia_input_test_world_poll_providers,
};
mod common;
mod errors;
pub use errors::acacia_input_last_error;
mod helpers;

mod action_lookup;

pub use action_lookup::{
    acacia_input_action_value_kind, acacia_input_action_value_schema_hash, acacia_input_action_value_type_id,
    acacia_input_find_action,
};

mod action_state;

pub use action_state::{
    acacia_input_get_value, acacia_input_get_value_bool, acacia_input_get_value_custom, acacia_input_get_value_tagged,
    acacia_input_get_value_vec2, acacia_input_is_pressed, acacia_input_was_performed, acacia_input_was_pressed,
    acacia_input_was_released,
};

mod action_history;

pub use action_history::{
    acacia_input_get_phase, acacia_input_phase_duration, acacia_input_press_count, acacia_input_read_history,
    acacia_input_read_history_with_payloads, acacia_input_read_trace_with_payloads, acacia_input_was_performed_within,
    acacia_input_was_released_within,
};

mod control_reads;

pub use control_reads::{acacia_input_read_control, acacia_input_read_control_custom};

mod device_inventory;

pub use device_inventory::{
    acacia_input_device_control_binding_kind, acacia_input_device_control_count, acacia_input_device_control_name,
    acacia_input_device_control_value_kind, acacia_input_device_control_value_schema_hash,
    acacia_input_device_control_value_type_id, acacia_input_device_count, acacia_input_device_id,
    acacia_input_device_name, acacia_input_device_type,
};

mod platform_users;

pub use platform_users::{acacia_input_device_platform_user, acacia_input_user_platform_user};

mod schemes;

pub use schemes::{acacia_input_active_scheme, acacia_input_set_scheme};

mod system;

pub use system::{
    acacia_input_get_frame_delta, acacia_input_get_frame_number, acacia_input_has_keyboard, acacia_input_has_mouse,
    acacia_input_motion_sensor_permission, acacia_input_motion_sensors_get_enabled,
    acacia_input_motion_sensors_set_enabled,
};

mod contexts;

pub use contexts::{
    acacia_input_context_is_active, acacia_input_pop_context, acacia_input_pop_session_contexts,
    acacia_input_push_context,
};

mod test_world;

pub use test_world::{
    acacia_input_test_world_advance_frame, acacia_input_test_world_declare_scheme, acacia_input_test_world_hold_keys,
    acacia_input_test_world_inject_button, acacia_input_test_world_install, acacia_input_test_world_load_actions,
    acacia_input_test_world_step_fixed, acacia_input_test_world_text, acacia_input_test_world_uninstall,
};

mod raw_keyboard;

pub use raw_keyboard::{
    acacia_input_keyboard_is_down, acacia_input_keyboard_is_held, acacia_input_keyboard_is_up,
    acacia_input_keyboard_text, acacia_input_test_key_name,
};

mod raw_mouse;

pub use raw_mouse::{
    acacia_input_mouse_delta, acacia_input_mouse_is_down, acacia_input_mouse_is_held, acacia_input_mouse_is_up,
    acacia_input_mouse_position, acacia_input_mouse_scroll_delta,
};

mod cursor;

pub use cursor::{acacia_cursor_set, acacia_cursor_set_icon, acacia_input_test_cursor_icon_name};

mod text;

#[cfg(feature = "window")]
pub use text::claim_game_text_input;
pub use text::{
    acacia_input_text_cancelled, acacia_input_text_composition, acacia_input_text_session_begin,
    acacia_input_text_session_end, acacia_input_text_session_set_candidate_area, acacia_input_text_sessions_end,
    acacia_input_text_submitted,
};

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(all(test, feature = "input-maps"))]
#[path = "tests/mod.rs"]
mod tests;

#[cfg(feature = "input-maps")]
mod user_access;

mod users;
pub use users::{
    acacia_input_add_user, acacia_input_pair_device, acacia_input_paired_devices, acacia_input_remove_user,
    acacia_input_unpair_device, acacia_input_user_count, acacia_input_user_indices, acacia_input_user_is_valid,
};

mod fixed;
pub use fixed::{
    acacia_input_fixed_reader_create, acacia_input_fixed_reader_release, acacia_input_fixed_reader_sample,
};

mod names;
pub use names::{
    acacia_input_intern_name, acacia_input_interned_name, acacia_input_layout_base, acacia_input_layout_is,
};
mod device_reads;
pub use device_reads::{
    acacia_input_device_connected, acacia_input_device_control_edge, acacia_input_device_control_path,
    acacia_input_device_control_usages, acacia_input_device_layout, acacia_input_device_user,
    acacia_input_read_device_control,
};
mod test_devices;
pub use test_devices::acacia_input_test_world_device_frame;

mod bindings;
pub use bindings::{
    acacia_input_binding_conflict, acacia_input_binding_count, acacia_input_binding_get_state,
    acacia_input_binding_override, acacia_input_binding_reset, acacia_input_binding_resolve,
    acacia_input_bindings_reset, acacia_input_processor_overrides_get, acacia_input_processor_overrides_set,
};

mod binding_overrides;
pub use binding_overrides::{
    acacia_input_binding_overrides_load, acacia_input_binding_overrides_parse, acacia_input_binding_overrides_save,
};

mod rebinding;
pub use rebinding::{acacia_input_rebind_cancel, acacia_input_rebind_get_state, acacia_input_rebind_start};

mod binding_display;
pub use binding_display::{acacia_input_binding_glyph, acacia_input_device_display_name, acacia_input_device_glyph};

mod haptics;
pub use haptics::{
    acacia_input_rumble_get_enabled, acacia_input_rumble_get_strength, acacia_input_rumble_set_enabled,
    acacia_input_rumble_set_strength, acacia_input_user_rumble, acacia_input_user_rumble_curves,
    acacia_input_user_rumble_triggers, acacia_input_user_set_light_bar_color, acacia_input_user_set_trigger_effect,
    acacia_input_user_stop_rumble,
};
mod test_haptics;
pub use test_haptics::acacia_input_test_world_haptics;

mod touch;
pub use touch::{acacia_input_get_touch, acacia_input_touch_count, acacia_input_touchscreen_available};

mod gestures;
pub use gestures::{acacia_input_read_pan_gestures, acacia_input_read_pinch_gestures};

pub mod conversions;
#[cfg(feature = "input-maps")]
mod data_asset;
mod registration;
pub(crate) fn read_input<T>(
    f: impl FnOnce(&acacia_input::engine::InputState) -> T,
) -> Result<T, acacia_scripting_core::StatusCode> {
    acacia_scripting_core::ffi::access::read_resource::<acacia_input::Input, _>(|input| {
        f(acacia_input::engine::InputState::of(input))
    })
}

pub(crate) fn write_input<T>(
    f: impl FnOnce(&mut acacia_input::engine::InputState) -> T,
) -> Result<T, acacia_scripting_core::StatusCode> {
    acacia_scripting_core::ffi::access::write_resource::<acacia_input::Input, _>(|input| {
        f(acacia_input::engine::InputState::of_mut(input))
    })
}

pub fn register() {
    registration::register();
    retain_domain_ffi_exports();
}

acacia_scripting_core::domain_ffi_exports! {
    domain: "input",
    exports: [
        acacia_input_last_error,
        acacia_input_get_phase,
        acacia_input_was_performed_within,
        acacia_input_was_released_within,
        acacia_input_phase_duration,
        acacia_input_press_count,
        acacia_input_read_history,
        acacia_input_read_history_with_payloads,
        acacia_input_read_trace_with_payloads,
        acacia_input_find_action,
        acacia_input_action_value_kind,
        acacia_input_action_value_type_id,
        acacia_input_action_value_schema_hash,
        acacia_input_is_pressed,
        acacia_input_was_pressed,
        acacia_input_was_released,
        acacia_input_was_performed,
        acacia_input_get_value,
        acacia_input_get_value_bool,
        acacia_input_get_value_vec2,
        acacia_input_get_value_tagged,
        acacia_input_get_value_custom,
        acacia_input_device_display_name,
        acacia_input_device_glyph,
        acacia_input_binding_glyph,
        acacia_input_binding_overrides_save,
        acacia_input_binding_overrides_parse,
        acacia_input_binding_overrides_load,
        acacia_input_binding_count,
        acacia_input_binding_resolve,
        acacia_input_binding_get_state,
        acacia_input_binding_override,
        acacia_input_binding_reset,
        acacia_input_bindings_reset,
        acacia_input_binding_conflict,
        acacia_input_processor_overrides_get,
        acacia_input_processor_overrides_set,
        acacia_input_push_context,
        acacia_input_pop_context,
        acacia_input_context_is_active,
        acacia_input_pop_session_contexts,
        acacia_input_read_control_custom,
        acacia_input_read_control,
        acacia_cursor_set,
        acacia_cursor_set_icon,
        acacia_input_test_cursor_icon_name,
        acacia_input_device_count,
        acacia_input_device_id,
        acacia_input_device_type,
        acacia_input_device_name,
        acacia_input_device_control_count,
        acacia_input_device_control_name,
        acacia_input_device_control_value_kind,
        acacia_input_device_control_binding_kind,
        acacia_input_device_control_value_type_id,
        acacia_input_device_control_value_schema_hash,
        acacia_input_device_connected,
        acacia_input_device_user,
        acacia_input_device_layout,
        acacia_input_device_control_path,
        acacia_input_device_control_usages,
        acacia_input_device_control_edge,
        acacia_input_read_device_control,
        acacia_input_fixed_reader_create,
        acacia_input_fixed_reader_release,
        acacia_input_fixed_reader_sample,
        acacia_input_user_rumble,
        acacia_input_user_stop_rumble,
        acacia_input_user_rumble_triggers,
        acacia_input_user_rumble_curves,
        acacia_input_user_set_trigger_effect,
        acacia_input_user_set_light_bar_color,
        acacia_input_rumble_get_enabled,
        acacia_input_rumble_set_enabled,
        acacia_input_rumble_get_strength,
        acacia_input_rumble_set_strength,
        acacia_input_intern_name,
        acacia_input_interned_name,
        acacia_input_layout_base,
        acacia_input_layout_is,
        acacia_input_device_platform_user,
        acacia_input_user_platform_user,
        acacia_input_provider_write_action,
        acacia_input_provider_take_maps,
        acacia_input_provider_map_name,
        acacia_input_open_binding_panel,
        acacia_input_provider_layouts,
        acacia_input_provider_write,
        acacia_input_provider_display,
        acacia_input_provider_usage,
        acacia_input_provider_create,
        acacia_input_provider_close,
        acacia_input_provider_add_device,
        acacia_input_provider_remove_device,
        acacia_input_provider_take_rumble,
        acacia_input_test_world_poll_providers,
        acacia_input_keyboard_is_down,
        acacia_input_keyboard_is_held,
        acacia_input_keyboard_is_up,
        acacia_input_keyboard_text,
        acacia_input_test_key_name,
        acacia_input_mouse_is_down,
        acacia_input_mouse_is_held,
        acacia_input_mouse_is_up,
        acacia_input_mouse_position,
        acacia_input_mouse_delta,
        acacia_input_mouse_scroll_delta,
        acacia_input_rebind_start,
        acacia_input_rebind_get_state,
        acacia_input_rebind_cancel,
        acacia_input_active_scheme,
        acacia_input_set_scheme,
        acacia_input_has_keyboard,
        acacia_input_has_mouse,
        acacia_input_get_frame_number,
        acacia_input_get_frame_delta,
        acacia_input_motion_sensors_get_enabled,
        acacia_input_motion_sensors_set_enabled,
        acacia_input_motion_sensor_permission,
        acacia_input_test_world_device_frame,
        acacia_input_test_world_haptics,
        acacia_input_test_world_install,
        acacia_input_test_world_uninstall,
        acacia_input_test_world_inject_button,
        acacia_input_test_world_declare_scheme,
        acacia_input_test_world_advance_frame,
        acacia_input_test_world_load_actions,
        acacia_input_test_world_hold_keys,
        acacia_input_test_world_step_fixed,
        acacia_input_test_world_text,
        acacia_input_text_session_begin,
        acacia_input_text_session_set_candidate_area,
        acacia_input_text_session_end,
        acacia_input_text_sessions_end,
        acacia_input_text_composition,
        acacia_input_text_submitted,
        acacia_input_text_cancelled,
        acacia_input_touchscreen_available,
        acacia_input_touch_count,
        acacia_input_get_touch,
        acacia_input_read_pan_gestures,
        acacia_input_read_pinch_gestures,
        acacia_input_user_count,
        acacia_input_user_is_valid,
        acacia_input_user_indices,
        acacia_input_add_user,
        acacia_input_remove_user,
        acacia_input_pair_device,
        acacia_input_unpair_device,
        acacia_input_paired_devices,
    ],
}

pub mod ffi_types {
    include!("ffi_types_input.rs");
}

#[cfg(all(test, not(feature = "input-maps")))]
#[path = "tests/raw_only.rs"]
mod raw_only_tests;

#[cfg(test)]
#[path = "tests/ffi_types.rs"]
mod ffi_type_tests;

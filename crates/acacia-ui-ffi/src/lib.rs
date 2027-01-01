mod fallback;
mod managed_listener;
use acacia_ffi_abi::{ArgError, In, Out, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{
    read_component_or_report, read_world as with_world, write_world as with_world_mut,
};
use acacia_scripting_core::{FfiEntity, StatusCode, report};

pub use fallback::{UIDomFallback, UIDomFallbackGuard, bind_dom_fallback};

#[path = "ui/helpers.rs"]
mod helpers;

pub use helpers::{FfiDomRect, FfiUICanvas, FfiUICanvasMount, acacia_ui_last_error, ui_error_status};
use helpers::{
    bits_to_optional_entity, frame_mode_to_u8, optional_entity_to_bits, render_mode_to_u8, require_canvas,
    scale_mode_to_u8, screen_match_mode_to_u8, u8_to_frame_mode, u8_to_render_mode, u8_to_scale_mode,
    u8_to_screen_match_mode, ui_document_handle, validate_canvas_world_settings, validate_screen_space_camera_target,
    validate_target_camera, validate_target_window, validate_world_placement, validate_world_space_placement,
};

#[path = "ui/canvas.rs"]
mod canvas;
pub use canvas::{
    acacia_ui_canvas_add, acacia_ui_canvas_get, acacia_ui_canvas_get_clock, acacia_ui_canvas_get_effective_clock,
    acacia_ui_canvas_remove, acacia_ui_canvas_set, acacia_ui_canvas_set_clock,
};

#[path = "ui/mount.rs"]
mod mount;
pub use mount::{acacia_ui_canvas_mount_get, acacia_ui_canvas_mount_set};

#[path = "ui/element_image.rs"]
mod element_image;
pub use element_image::{acacia_ui_element_image_get, acacia_ui_element_image_set};

#[path = "ui/document.rs"]
mod document;
pub use document::{
    acacia_ui_document_active_element, acacia_ui_document_clear_focus, acacia_ui_document_element_from_point,
    acacia_ui_document_get_element, acacia_ui_document_get_element_by_id, acacia_ui_document_get_instance,
    acacia_ui_document_is_mounted, acacia_ui_document_move_focus, acacia_ui_document_query_selector,
    acacia_ui_document_query_selector_all, acacia_ui_document_resolve_state, acacia_ui_document_root,
};

#[path = "ui/element.rs"]
mod element;
pub use element::{
    acacia_ui_element_get_attribute, acacia_ui_element_get_text_content, acacia_ui_element_has_attribute,
    acacia_ui_element_id, acacia_ui_element_parent_element, acacia_ui_element_query_selector,
    acacia_ui_element_query_selector_all, acacia_ui_element_remove_attribute, acacia_ui_element_set_attribute,
    acacia_ui_element_set_text_content, acacia_ui_element_tag_name,
};

#[path = "ui/element_style.rs"]
mod element_style;
pub use element_style::{
    acacia_ui_element_class_contains, acacia_ui_element_class_replace, acacia_ui_element_class_set,
    acacia_ui_element_style_get_property, acacia_ui_element_style_remove_property,
    acacia_ui_element_style_set_property,
};

#[path = "ui/element_controls.rs"]
mod element_controls;
pub use element_controls::{
    acacia_ui_element_get_checked, acacia_ui_element_get_enabled, acacia_ui_element_get_expanded,
    acacia_ui_element_get_hidden, acacia_ui_element_get_input_mode, acacia_ui_element_get_read_only,
    acacia_ui_element_get_value, acacia_ui_element_get_value_as_number, acacia_ui_element_set_checked,
    acacia_ui_element_set_enabled, acacia_ui_element_set_expanded, acacia_ui_element_set_hidden,
    acacia_ui_element_set_input_mode, acacia_ui_element_set_read_only, acacia_ui_element_set_value,
    acacia_ui_element_set_value_as_number,
};

#[path = "ui/element_selection.rs"]
mod element_selection;
pub use element_selection::{
    acacia_ui_element_get_selected_index, acacia_ui_element_get_selected_key, acacia_ui_element_get_selected_keys,
    acacia_ui_element_get_state, acacia_ui_element_get_text_selection, acacia_ui_element_get_tree_expanded,
    acacia_ui_element_replace_selection, acacia_ui_element_set_selected_index, acacia_ui_element_set_selected_key,
    acacia_ui_element_set_selected_keys, acacia_ui_element_set_state, acacia_ui_element_set_text_ranges,
    acacia_ui_element_set_text_selection, acacia_ui_element_set_tree_expanded,
};

#[path = "ui/element_interaction.rs"]
mod element_interaction;
pub use element_interaction::{
    acacia_ui_element_add_event_listener, acacia_ui_element_blur, acacia_ui_element_check_visibility,
    acacia_ui_element_close, acacia_ui_element_dispatch_event, acacia_ui_element_focus,
    acacia_ui_element_get_bounding_client_rect, acacia_ui_element_get_scroll_offset,
    acacia_ui_element_remove_event_listener, acacia_ui_element_scroll_into_view, acacia_ui_element_set_scroll_offset,
    acacia_ui_element_show_modal, acacia_ui_element_show_popover, acacia_ui_element_toggle_popover,
};

#[path = "ui/media_preferences.rs"]
mod media_preferences;
pub use media_preferences::{
    acacia_ui_media_preferences_get_reduced_motion, acacia_ui_media_preferences_get_text_scale,
    acacia_ui_media_preferences_reset_reduced_motion, acacia_ui_media_preferences_reset_text_scale,
    acacia_ui_media_preferences_set_reduced_motion, acacia_ui_media_preferences_set_text_scale,
};

#[path = "ui/binding_collection.rs"]
mod binding_collection;
pub use binding_collection::{
    acacia_ui_binding_apply, acacia_ui_binding_get, acacia_ui_binding_set, acacia_ui_collection_apply_diff,
    acacia_ui_collection_find_item, acacia_ui_collection_focus_item, acacia_ui_collection_get_count,
    acacia_ui_collection_replace, acacia_ui_draw_replace,
};

pub fn register() {
    struct UICanvas;
    acacia_scripting_ffi::package_hooks::register_schedule_hooks::<UICanvas>(
        acacia_scripting_ffi::package_hooks::ScheduleHooks {
            // Managed listeners whose slots dropped get their GC handles
            // freed once a frame.
            before_dispatch: Some(|app| {
                app.add_exclusive_system_to_set(
                    acacia_ecs::Phase::EarlyUpdate,
                    "ui_managed_listener_release",
                    managed_listener::release_handles,
                );
            }),
            ..Default::default()
        },
    );
    acacia_scripting_ffi::package_hooks::register_administrative_reset_hook::<UICanvas>(
        managed_listener::forget_released_handles,
    );
    acacia_scripting_ffi::ffi::component_probe::register_component_probe::<UICanvas>(
        |world, entity, kind| match kind {
            20 => acacia_scripting_ffi::component_exists!(20, world, entity, acacia_ui_mount::UICanvas),
            _ => None,
        },
    );
    acacia_scripting_core::requested_assets::register::<UICanvas>(&["acacia.uicore.cascadingstylesheets"]);
    retain_domain_ffi_exports();
}

acacia_scripting_core::domain_ffi_exports! {
    domain: "acacia-ui-ffi",
    exports: [
        acacia_ui_canvas_add,
        acacia_ui_canvas_get,
        acacia_ui_canvas_get_clock,
        acacia_ui_canvas_get_effective_clock,
        acacia_ui_canvas_remove,
        acacia_ui_canvas_set,
        acacia_ui_canvas_set_clock,
        acacia_ui_canvas_mount_get,
        acacia_ui_canvas_mount_set,
        acacia_ui_element_image_get,
        acacia_ui_element_image_set,
        acacia_ui_document_is_mounted,
        acacia_ui_document_get_instance,
        acacia_ui_document_root,
        acacia_ui_document_active_element,
        acacia_ui_document_get_element,
        acacia_ui_document_get_element_by_id,
        acacia_ui_document_query_selector,
        acacia_ui_document_query_selector_all,
        acacia_ui_document_element_from_point,
        acacia_ui_document_resolve_state,
        acacia_ui_document_clear_focus,
        acacia_ui_document_move_focus,
        acacia_ui_element_query_selector,
        acacia_ui_element_query_selector_all,
        acacia_ui_element_tag_name,
        acacia_ui_element_id,
        acacia_ui_element_parent_element,
        acacia_ui_element_get_text_content,
        acacia_ui_element_set_text_content,
        acacia_ui_element_get_attribute,
        acacia_ui_element_set_attribute,
        acacia_ui_element_remove_attribute,
        acacia_ui_element_has_attribute,
        acacia_ui_element_class_set,
        acacia_ui_element_class_contains,
        acacia_ui_element_class_replace,
        acacia_ui_element_style_get_property,
        acacia_ui_element_style_set_property,
        acacia_ui_element_style_remove_property,
        acacia_ui_element_get_hidden,
        acacia_ui_element_set_hidden,
        acacia_ui_element_get_enabled,
        acacia_ui_element_set_enabled,
        acacia_ui_element_get_value,
        acacia_ui_element_set_value,
        acacia_ui_element_get_value_as_number,
        acacia_ui_element_set_value_as_number,
        acacia_ui_element_get_checked,
        acacia_ui_element_set_checked,
        acacia_ui_element_get_read_only,
        acacia_ui_element_set_read_only,
        acacia_ui_element_get_input_mode,
        acacia_ui_element_set_input_mode,
        acacia_ui_element_get_expanded,
        acacia_ui_element_set_expanded,
        acacia_ui_element_get_selected_index,
        acacia_ui_element_set_selected_index,
        acacia_ui_element_get_selected_key,
        acacia_ui_element_set_selected_key,
        acacia_ui_element_get_selected_keys,
        acacia_ui_element_set_selected_keys,
        acacia_ui_element_get_text_selection,
        acacia_ui_element_set_text_selection,
        acacia_ui_last_error,
        acacia_ui_element_replace_selection,
        acacia_ui_element_set_text_ranges,
        acacia_ui_element_get_tree_expanded,
        acacia_ui_element_set_tree_expanded,
        acacia_ui_element_get_state,
        acacia_ui_element_set_state,
        acacia_ui_element_check_visibility,
        acacia_ui_element_get_bounding_client_rect,
        acacia_ui_element_get_scroll_offset,
        acacia_ui_element_set_scroll_offset,
        acacia_ui_element_focus,
        acacia_ui_element_blur,
        acacia_ui_element_show_modal,
        acacia_ui_element_close,
        acacia_ui_element_show_popover,
        acacia_ui_element_toggle_popover,
        acacia_ui_element_scroll_into_view,
        acacia_ui_element_add_event_listener,
        acacia_ui_element_remove_event_listener,
        acacia_ui_element_dispatch_event,
        acacia_ui_binding_get,
        acacia_ui_binding_set,
        acacia_ui_binding_apply,
        acacia_ui_collection_get_count,
        acacia_ui_collection_replace,
        acacia_ui_collection_apply_diff,
        acacia_ui_collection_find_item,
        acacia_ui_collection_focus_item,
        acacia_ui_draw_replace,
        acacia_ui_media_preferences_get_text_scale,
        acacia_ui_media_preferences_set_text_scale,
        acacia_ui_media_preferences_reset_text_scale,
        acacia_ui_media_preferences_get_reduced_motion,
        acacia_ui_media_preferences_set_reduced_motion,
        acacia_ui_media_preferences_reset_reduced_motion,
    ],
}

#[cfg(test)]
#[path = "tests/ui/mod.rs"]
mod tests;

pub mod ffi_types {
    use acacia_scripting_core::types::FfiTextureRef;

    include!("ffi_types_ui.rs");
}

use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{
    read_component_or_report, read_world as with_world, write_world as with_world_mut,
};
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::StatusCode;

#[path = "ui/helpers.rs"]
mod helpers;

pub use helpers::FfiUiCanvas;
use helpers::{
    optional_entity_to_bits, read_utf8, render_mode_to_u8, scale_mode_to_u8,
    screen_match_mode_to_u8, u8_to_render_mode, u8_to_scale_mode, u8_to_screen_match_mode,
    ui_document_handle, validate_canvas_world_settings, validate_screen_space_camera_target,
    validate_target_camera, validate_target_window, validate_world_placement,
    validate_world_space_placement,
};

#[path = "ui/binding.rs"]
mod binding;
pub use binding::*;

#[path = "ui/collection.rs"]
mod collection;
pub use collection::*;

#[path = "ui/canvas.rs"]
mod canvas;
pub use canvas::*;

#[path = "ui/presentation.rs"]
mod presentation;
pub use presentation::*;

#[path = "ui/focus.rs"]
mod focus;
pub use focus::*;

#[path = "ui/value.rs"]
mod value;
pub use value::*;

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "../tests/ffi/ui/mod.rs"]
mod tests;

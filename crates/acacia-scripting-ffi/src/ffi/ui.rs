use acacia_scripting_core::abi::{
    ArgError, In, Out, copy_exact, out_slice, query_out_slice, required, slice, utf8,
};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{
    read_component_or_report, read_world as with_world, write_world as with_world_mut,
};
use acacia_scripting_core::{FfiEntity, StatusCode, report};

#[path = "ui/helpers.rs"]
mod helpers;

pub use helpers::{FfiUiCanvas, FfiUiCanvasMount};
use helpers::{
    bits_to_optional_entity, optional_entity_to_bits, render_mode_to_u8, require_canvas,
    scale_mode_to_u8, screen_match_mode_to_u8, u8_to_render_mode, u8_to_scale_mode,
    u8_to_screen_match_mode, ui_document_handle, validate_canvas_world_settings,
    validate_screen_space_camera_target, validate_target_camera, validate_target_window,
    validate_world_placement, validate_world_space_placement,
};

#[path = "ui/canvas.rs"]
mod canvas;
pub use canvas::*;

#[path = "ui/mount.rs"]
mod mount;
pub use mount::*;

#[path = "ui/presentation.rs"]
mod presentation;
pub use presentation::*;

#[path = "ui/render_texture.rs"]
mod render_texture;
pub use render_texture::{acacia_ui_element_render_texture_set, acacia_ui_element_texture_set};

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "../tests/ffi/ui/mod.rs"]
mod tests;

#[path = "ui/direct.rs"]
mod direct;
pub use direct::*;

#[path = "ui/text_renderer.rs"]
mod text_renderer;
pub use text_renderer::*;

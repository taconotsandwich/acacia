use acacia_scripting_core::abi::{ArgError, In, Out, copy_exact, query_out_slice, required, slice, utf8};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{
    read_component_or_report, read_world as with_world, write_world as with_world_mut,
};
use acacia_scripting_core::{FfiEntity, StatusCode, report};

#[path = "ui/helpers.rs"]
mod helpers;

pub use helpers::{FfiUiCanvas, FfiUiCanvasMount};
use helpers::{
    bits_to_optional_entity, optional_entity_to_bits, render_mode_to_u8, require_canvas, scale_mode_to_u8,
    screen_match_mode_to_u8, u8_to_render_mode, u8_to_scale_mode, u8_to_screen_match_mode, ui_document_handle,
    validate_canvas_world_settings, validate_screen_space_camera_target, validate_target_camera,
    validate_target_window, validate_world_placement, validate_world_space_placement,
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

#[path = "ui/presentation.rs"]
mod presentation;
pub use presentation::acacia_ui_presentation_canvas_alive;

#[path = "ui/render_texture.rs"]
mod render_texture;
pub use render_texture::{acacia_ui_element_render_texture_set, acacia_ui_element_texture_set};

#[path = "ui/direct.rs"]
mod direct;
pub use direct::{acacia_ui_presentation_execute, acacia_ui_presentation_result_release};

#[path = "ui/timeline.rs"]
mod timeline;
pub use helpers::FfiUiElementTarget;
pub use timeline::{acacia_ui_timeline_override_set, acacia_ui_timeline_resolve_element, acacia_ui_timeline_value_set};

#[path = "ui/screen_flow.rs"]
mod screen_flow;
pub use screen_flow::{
    acacia_ui_screen_depth, acacia_ui_screen_pop, acacia_ui_screen_push, acacia_ui_screen_replace, acacia_ui_screen_top,
};

#[path = "ui/text_renderer.rs"]
mod text_renderer;
pub use text_renderer::{
    FfiTextRenderer, acacia_ui_text_renderer_add, acacia_ui_text_renderer_get, acacia_ui_text_renderer_remove,
    acacia_ui_text_renderer_set, acacia_ui_text_renderer_text_read, acacia_ui_text_renderer_text_set,
};

pub fn register() {
    struct UiCanvas;
    acacia_scripting_ffi::ffi::component_probe::register_component_probe::<UiCanvas>(
        |world, entity, kind| match kind {
            20 => acacia_scripting_ffi::component_exists!(20, world, entity, acacia_ui_mount::UICanvas),
            _ => None,
        },
    );
    struct TextRenderer;
    acacia_scripting_ffi::ffi::component_probe::register_component_probe::<TextRenderer>(|world, entity, kind| {
        match kind {
            65 => acacia_scripting_ffi::component_exists!(
                65,
                acacia_ui_mount::TextRenderer,
                text_renderer::text_renderer_exists(world, entity),
            ),
            _ => None,
        }
    });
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
        acacia_ui_presentation_canvas_alive,
        acacia_ui_element_render_texture_set,
        acacia_ui_element_texture_set,
        acacia_ui_presentation_execute,
        acacia_ui_presentation_result_release,
        acacia_ui_timeline_resolve_element,
        acacia_ui_timeline_override_set,
        acacia_ui_timeline_value_set,
        acacia_ui_screen_push,
        acacia_ui_screen_replace,
        acacia_ui_screen_pop,
        acacia_ui_screen_depth,
        acacia_ui_screen_top,
        acacia_ui_text_renderer_add,
        acacia_ui_text_renderer_get,
        acacia_ui_text_renderer_remove,
        acacia_ui_text_renderer_set,
        acacia_ui_text_renderer_text_read,
        acacia_ui_text_renderer_text_set,
        #[cfg(feature = "test-fixtures")]
        acacia_test_tween_ui_install,
        #[cfg(feature = "test-fixtures")]
        acacia_test_tween_ui_element,
        #[cfg(feature = "test-fixtures")]
        acacia_test_tween_ui_value,
        #[cfg(feature = "test-fixtures")]
        acacia_test_tween_ui_change,
    ],
}

#[cfg(test)]
#[path = "tests/ui/mod.rs"]
mod tests;

#[cfg(feature = "test-fixtures")]
pub mod tween_test_fixtures;
#[cfg(feature = "test-fixtures")]
pub use tween_test_fixtures::{
    acacia_test_tween_ui_change, acacia_test_tween_ui_element, acacia_test_tween_ui_install, acacia_test_tween_ui_value,
};

#[cfg(feature = "test-support")]
pub mod test_support {
    pub use acacia_events::EngineEventQueue;
    pub use acacia_ui::UiPlugin;
    pub use acacia_ui_api::{
        UiActionModifiers, UiActionPayload, UiActionPayloadData, UiCollectionId, UiElementId, UiEventId, UiEventPhase,
        UiPointerButton, UiPointerButtons, UiPointerFacts, UiPointerId, UiPointerType, UiUnitScalar,
    };
    pub use acacia_ui_compiler::{assemble_authoring_manifest, compile_ui_document};
    pub use acacia_ui_core::{CompiledUiDocument, CompiledUiDocumentLoader};
    pub use acacia_ui_mount::{
        CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas, UiActionQueueExt, UiActionSink, UiActionSource,
        UiDocumentStore, UiSelectionKey, presentation_collection, presentation_element_rect, presentation_text,
    };
    pub use acacia_ui_script;
}

pub mod ffi_types {
    include!("ffi_types_ui.rs");
}

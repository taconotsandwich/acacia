use crate::*;
pub(crate) use acacia_ui_mount::UIActionQueueExt;
use acacia_ui_mount::systems::*;

use acacia_ui_mount::popup::UIPopupAnchor;

use acacia_ui_mount::semantics::{UISemanticRole, UISemanticValue};
use acacia_ui_mount::test_support::systems::*;
use {acacia_window::WindowCommand, acacia_window::WindowCommands};

use acacia_ui_mount::popup::UIPopupBehavior;

use acacia_ecs::World;

use acacia_ui_api::{UiActionPayloadData, UiEventId, UiEventPhase, UiPropertyId};

use acacia_ui_mount::mounted::UIDocumentStore;

use acacia_ui_layout::DirtyFlags;

use {
    acacia_ui_paint::UIDrawList, acacia_ui_paint::UIOverlayDrawList, acacia_ui_paint::UIScreenCameraDrawList,
    acacia_ui_paint::UIWorldSpaceDrawList,
};

use acacia_ui_text::{FontSystem, GlyphAtlas};

use acacia_window::{PRIMARY_WINDOW_ID, WindowState};

pub mod event_delivery;
pub mod key_claims;
pub mod key_order;
pub mod key_repeat;
pub mod keyed;
pub mod popup_tooltip;
pub mod table;
pub mod tree;
include!("gestures.rs");
include!("drag.rs");
include!("window_routing.rs");
include!("pointer_capture.rs");
include!("focus_scopes.rs");
include!("focus_navigation.rs");
include!("shortcuts.rs");
include!("paint_and_css.rs");
include!("presentation_states.rs");
include!("native_controls.rs");
include!("semantics.rs");
include!("controls_and_nine_slice.rs");
include!("text_input_unicode.rs");
include!("text_input_selection.rs");
include!("text_input_clipboard.rs");
include!("text_input_ime.rs");
include!("scrolling.rs");
include!("scrollbars.rs");
include!("popup_modal.rs");

pub mod popup_authored;

pub mod panels;

/// Runs the full bare-world UI input cycle across `acacia-window`,
/// `acacia-input`'s `UiInputPort`, and `acacia-ui-input`.
pub fn step_ui_input(world: &mut World) {
    acacia_window::sync_window_input_feed(world);
    acacia_input::sync_world_ui_input_port(world);
    ui_input_system(world);
    acacia_input::sync_world_ui_context_and_cursor(world);
    acacia_window::sync_input_cursor_commands(world);
}

/// Put the pointer at `position` holding nothing, and route that frame.
pub(crate) fn hover_at(world: &mut World, position: [f32; 2]) {
    report_pointer(world, PRIMARY_WINDOW_ID, position, &[]);
}

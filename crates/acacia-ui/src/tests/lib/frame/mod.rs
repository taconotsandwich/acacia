//! The systems tests that reach more than one layer: they paint a frame and
//! route events against what it drew, or run the frame a script is scheduled
//! in.

use acacia_ui_input::test_support::*;
use acacia_ui_input::ui_input_system;

use acacia_ui_draw::ui_paint_system;

use acacia_ecs::World;

use acacia_ui_api::{UiActionPayloadData, UiEventId, UiEventPhase, UiPropertyId};

use acacia_ui_mount::action_stream::UiActionStream;

use acacia_ui_mount::canvas::{CanvasScaleMode, CanvasScreenMatchMode};

use acacia_ui_mount::mounted::UiDocumentStore;

use acacia_ui_layout::DirtyFlags;

use {
    acacia_ui_paint::UiDrawList, acacia_ui_paint::UiOverlayDrawList,
    acacia_ui_paint::UiScreenCameraDrawList, acacia_ui_paint::UiWorldSpaceDrawList,
};

use acacia_ui_text::{FontSystem, GlyphAtlas};

use acacia_window::{PRIMARY_WINDOW_ID, WindowState};

use acacia_ui_draw::test_support::*;
use acacia_ui_mount::popup::UiPopupAnchor;
use acacia_ui_mount::systems::*;
use acacia_ui_mount::test_support::px_value;
use acacia_ui_mount::test_support::systems::*;

mod gallery;
mod retained_collections;
mod script;
include!("interaction_policy.rs");
mod canvas_mount;
mod caret_blink;
mod key_order;
mod key_repeat;
include!("native_controls.rs");
include!("control_appearance.rs");
include!("radio_progress.rs");
include!("select.rs");
include!("controls_and_nine_slice.rs");
include!("text_input_unicode.rs");
include!("text_input_placeholder.rs");
include!("text_input_selection.rs");
include!("field_content.rs");
include!("selection_fragment.rs");
include!("text_input_clipboard.rs");
include!("text_input_undo.rs");
include!("text_input_ime.rs");
include!("text_input_variants.rs");
include!("text_input_binding.rs");
include!("scrolling.rs");
include!("scrollbars.rs");
include!("scrollbar_style.rs");
include!("scrollbar_buttons.rs");
include!("split.rs");
include!("masks.rs");

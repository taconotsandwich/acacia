#![forbid(unsafe_code)]

use std::collections::HashMap;

use acacia_ecs::World;
use acacia_ui_api::{UiEventId, UiEventKey, UiEventPhase, UiPropertyId};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_paint::UiScreenCameraAuthoringPreview;
use acacia_ui_style::{PseudoState, UserSelect};
use acacia_window::WindowId;

use acacia_ui_mount::action_stream::UiActionStream;
use acacia_ui_mount::mounted::{MountedDom, MountedUiInstance, UiDocumentStore};

use acacia_ui_controls::StepOp;
use acacia_ui_text::{HistoryStep, TextEditKeys, TextFieldOp, TextFieldState};

use acacia_ui_mount::systems::controls::{
    self, ControlKind, control_kind, field_edit, is_within_disabled_control,
    nearest_interactive_control,
};
use acacia_ui_mount::systems::focus::{
    self, UiFocusModality, focus_target, push_focus_change, seat_focus,
};
use acacia_ui_mount::systems::hit_test::{hit_test_canvas_at, window_position_from_canvas};
use acacia_ui_mount::systems::scroll;
use acacia_ui_mount::{
    action_stream::UiActionSource,
    systems::{
        UiFrameContext, layout::screen_camera_viewport_for_state, push_text_changed, push_ui_event,
        ui_frame_context,
    },
};

mod cancel;
mod capture;
mod clipboard;
mod collection;
mod dispatch;
mod drag;
mod field_input;
mod frame;
mod gesture;
mod hit_test;
mod keyboard;
mod mounting;
mod navigate;
mod panels;
mod platform;
mod popup;
mod publish;
mod reduce;
mod routing;
mod scrolling;
mod select;
mod shortcut;
mod split;
mod system;
mod text_edit;
mod tree;
mod window;

pub use capture::UiPointerCapture;
use clipboard::{ClipboardIntent, apply_clipboard_frame};
use hit_test::{
    canvas_pointer_positions, node_accepts_input, release_lands, world_space_pointer_positions,
};
pub use platform::ui_accessibility_action_system;
pub use system::ui_input_system;

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;

#[cfg(any(test, feature = "test-support"))]
#[path = "tests/test_support/mod.rs"]
pub mod test_support;

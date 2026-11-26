use std::collections::HashMap;

use acacia_ecs::World;
use acacia_ui_api::{UiEventId, UiEventKey, UiEventPhase, UiPropertyId};
use acacia_ui_layout::{DirtyFlags, LayoutTree};
use acacia_ui_paint::{ClipId, ClipTree, UiScreenCameraAuthoringPreview, UiViewSpace};
use acacia_ui_style::{Display, PseudoState, UserSelect, Visibility};
use acacia_window::WindowId;
use glam::{Mat4, Vec3, Vec4};

use crate::action_stream::UiActionStream;
use crate::mounted::{MountedDom, MountedUiInstance, UiDocumentStore};

use acacia_ui_controls::StepOp;
use acacia_ui_text::{HistoryStep, TextEditKeys, TextFieldOp, TextFieldState};

use super::controls::{
    self, ControlKind, control_kind, field_edit, is_within_disabled_control,
    nearest_interactive_control,
};
use super::focus::{self, UiFocusModality, focus_target, push_focus_change, seat_focus};
use super::scroll;
use super::{
    UiActionSource, UiFrameContext, authoring_screen_camera_target, canvas_layout_size,
    push_text_changed, push_ui_event, screen_camera_viewport_for_state, ui_frame_context,
};

mod cancel;
mod capture;
mod clipboard;
mod collection;
mod coverage;
pub(in crate::systems) use coverage::share_coverage;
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
#[cfg(test)]
pub(super) use hit_test::canvas_pointer_position;
use hit_test::canvas_pointer_positions;
pub use hit_test::{canvas_position_from_window, hit_test_canvas_at, hit_test_canvas_from_window};
use hit_test::{
    node_accepts_input, release_lands, window_position_from_canvas, world_space_pointer_positions,
};
pub use platform::ui_accessibility_action_system;
pub use system::ui_input_system;

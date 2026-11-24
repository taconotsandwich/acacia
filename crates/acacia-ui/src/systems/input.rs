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
    self, ControlKind, control_kind, is_within_disabled_control, nearest_interactive_control,
};
use super::scroll;
use super::{
    UiActionSource, UiFrameContext, authoring_screen_camera_target, canvas_layout_size,
    push_ui_event, screen_camera_viewport_for_state, ui_frame_context,
};

mod cancel;
mod capture;
mod clipboard;
mod collection;
mod coverage;
pub(crate) use collection::direction as collection_focus_step;
pub(in crate::systems) use coverage::share_coverage;
mod dispatch;
mod drag;
mod field_input;
pub(crate) mod focus;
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
mod split;
pub(crate) use split::SplitGrab;
mod shortcut;
mod system;
mod text_edit;
mod tree;
mod window;

pub use capture::UiPointerCapture;
use clipboard::{ClipboardIntent, apply_clipboard_frame};
pub(crate) use drag::DragState;
pub(crate) use focus::settle_state as settle_popup_focus;
pub use focus::{UiFocusModality, UiFocusScopeFrame, UiFocusScopeKind};
pub(crate) use gesture::GestureState;
#[cfg(test)]
pub(super) use hit_test::canvas_pointer_position;
use hit_test::canvas_pointer_positions;
pub use hit_test::{canvas_position_from_window, hit_test_canvas_at, hit_test_canvas_from_window};
use hit_test::{
    node_accepts_input, release_lands, window_position_from_canvas, world_space_pointer_positions,
};
pub(crate) use navigate::focus_step;
pub use platform::ui_accessibility_action_system;
pub(crate) use publish::{push_focus_change, push_scroll, push_text_changed};
pub(crate) use reduce::{FocusHandoff, focus_target, hand_focus, seat_focus};
pub use system::ui_input_system;
pub(crate) use text_edit::{PendingTextSelection, TypedField, apply_op as apply_text_field_op};

pub(crate) fn settle_focus_after_layout(world: &mut World) {
    focus::settle(world);
    let order = frame::routing_order(world);
    focus::settle_owners(world, &order, &[]);
}

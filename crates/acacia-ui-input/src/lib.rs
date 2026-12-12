#![forbid(unsafe_code)]

use std::collections::HashMap;

use acacia_ecs::World;
use acacia_ui_api::input_port::{
    UiCursorRequest, UiGestureContactInput, UiGestureEnv, UiGestureEvent, UiInputClipboardIntent, UiInputHistoryStep,
    UiInputKeyStep, UiInputPointerFrame, UiInputPointerStep, UiInputPort, UiInputStepOp, UiInputTextEditKeys,
    UiInputTextEvent, UiInputWheelPhase, UiInputWindowFrame, UiPanned, UiWindowReport,
};
use acacia_ui_api::{
    UiActionModifiers, UiActionPayloadData, UiEventId, UiEventKey, UiEventPhase, UiFocusDirection, UiPointerId,
    UiPointerType, UiPropertyId,
};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_paint::UiScreenCameraAuthoringPreview;
use acacia_ui_style::{PseudoState, UserSelect};
use acacia_window::WindowId;

use acacia_ui_mount::action_events::UiActionSink;
use acacia_ui_mount::mounted::{MountedDom, MountedUiInstance, UiDocumentStore};

use acacia_ui_controls::StepOp;
use acacia_ui_text::{HistoryStep, TextEditKeys, TextFieldOp, TextFieldState};

use acacia_ui_mount::systems::controls::{
    self, ControlKind, control_kind, field_edit, is_within_disabled_control, nearest_interactive_control,
};
use acacia_ui_mount::systems::focus::{self, UiFocusModality, focus_target, push_focus_change, seat_focus};
use acacia_ui_mount::systems::hit_test::{hit_test_canvas_at, window_position_from_canvas};
use acacia_ui_mount::systems::scroll;
use acacia_ui_mount::{
    action_events::UiActionSource,
    systems::{
        UiFrameContext, layout::screen_camera_viewport_for_state, push_text_changed, push_text_input, push_ui_event,
        ui_frame_context,
    },
};

mod cancel;
mod capture;
mod clipboard;
mod collection;
mod date_field;
mod default_action;
mod dispatch;
mod drag;
mod field_input;
mod file;
mod hit_test;
mod navigate;
pub mod osk;
mod panels;
mod picker;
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
use clipboard::apply_clipboard_frame;
pub use default_action::ui_event_dispatch_system;
use hit_test::{node_accepts_input, release_click_target, release_lands};
pub use osk::UiOnScreenKeyboard;
pub use platform::ui_accessibility_action_system;
pub use system::{publish_ui_context_claims, ui_input_system};

pub(crate) fn canvas_key(entity: acacia_core::Entity) -> u64 {
    (u64::from(entity.generation()) << 32) | u64::from(entity.index())
}

pub(crate) fn step_op_from_port(op: UiInputStepOp) -> StepOp {
    match op {
        UiInputStepOp::Increment => StepOp::Increment,
        UiInputStepOp::Decrement => StepOp::Decrement,
        UiInputStepOp::PageIncrement => StepOp::PageIncrement,
        UiInputStepOp::PageDecrement => StepOp::PageDecrement,
        UiInputStepOp::Home => StepOp::Home,
        UiInputStepOp::End => StepOp::End,
    }
}

pub(crate) fn history_from_port(step: UiInputHistoryStep) -> HistoryStep {
    match step {
        UiInputHistoryStep::Back => HistoryStep::Back,
        UiInputHistoryStep::Forward => HistoryStep::Forward,
    }
}

pub(crate) fn text_edit_keys_from_port(keys: UiInputTextEditKeys) -> TextEditKeys {
    TextEditKeys {
        backspace: keys.backspace,
        delete: keys.delete,
        left: keys.left,
        right: keys.right,
        up: keys.up,
        down: keys.down,
        home: keys.home,
        end: keys.end,
        extend: keys.extend,
        word: keys.word,
    }
}

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;

#[cfg(any(test, feature = "test-support"))]
#[path = "tests/test_support/mod.rs"]
pub mod test_support;

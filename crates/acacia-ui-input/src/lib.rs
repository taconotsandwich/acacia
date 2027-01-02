#![forbid(unsafe_code)]

use acacia_core::engine::EntityBits;
use std::collections::HashMap;

use acacia_core::{Entity, WindowId};
use acacia_ecs::World;
use acacia_ui_api::{
    UIActionModifiers, UIActionPayloadData, UIEventId, UIEventKey, UIEventPhase, UIFocusDirection, UIPointerId,
    UIPointerType, UIPropertyId,
};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_paint::UIScreenCameraAuthoringPreview;
use acacia_ui_style::{PseudoState, UserSelect};

use acacia_ui_mount::action_events::UIActionSink;
use acacia_ui_mount::ecs_dom::{UITreeView, UIWorldViews};
use acacia_ui_mount::mounted::{MountedUIInstance, UIDocumentStore};

use acacia_text::{HistoryStep, TextEditKeys, TextFieldOp, TextFieldState};
use acacia_ui_controls::StepOp;

use acacia_ui_mount::systems::controls::{
    self, ControlKind, control_kind, field_edit, is_within_disabled_control, nearest_interactive_control,
};
use acacia_ui_mount::systems::focus::{self, UIFocusModality, focus_target, push_focus_change, seat_focus};
use acacia_ui_mount::systems::hit_test::{hit_test_canvas_at, window_position_from_canvas};
use acacia_ui_mount::systems::scroll;
use acacia_ui_mount::{
    action_events::UIActionSource,
    systems::{
        UIFrameContext, layout::screen_camera_viewport_for_state, push_text_changed, push_text_input, push_ui_event,
        ui_frame_context,
    },
};

mod cancel;
mod capture;
mod captured_controls;
mod clipboard;
mod collection;
mod date_field;
mod default_action;
mod dispatch;
mod drag;
mod field_input;
mod file;
mod frame_builder;
mod hit_test;
mod input_types;
mod navigate;
pub mod osk;
mod osk_layout;
mod panels;
mod picker;
mod platform;
mod popup;
pub mod prompt;
mod publish;
mod reduce;
mod routing;
mod scrolling;
mod select;
mod split;
mod system;
mod text_edit;
mod tree;
mod window;

pub use capture::UIPointerCapture;
use clipboard::apply_clipboard_frame;
pub use default_action::ui_event_dispatch_system;
use hit_test::{node_accepts_input, release_click_target, release_lands};
use input_types::{
    UIInputClipboardIntent, UIInputComposition, UIInputHistoryStep, UIInputKeyStep, UIInputKeyTransition,
    UIInputPointerFrame, UIInputPointerStep, UIInputStepOp, UIInputTextEditKeys, UIInputTextEvent, UIInputWheel,
    UIInputWheelPhase, UIInputWindowFrame,
};
pub use osk::UIOnScreenKeyboard;
pub use platform::ui_accessibility_action_system;
pub use prompt::ui_input_prompt_sync_system;
pub use system::{ensure_ui_actions_enabled, publish_ui_context_claims, ui_input_system};

pub(crate) fn canvas_key(entity: Entity) -> u64 {
    (u64::from(entity.generation()) << 32) | u64::from(entity.index())
}

pub(crate) fn with_optional_resource<R: acacia_ecs::Resource, T>(
    world: &mut World,
    f: impl FnOnce(&mut World, Option<acacia_ecs::MutRef<'_, R>>) -> T,
) -> T {
    if world.resources().contains::<R>() {
        world
            .resource_scope::<R, _>(|world, res| f(world, Some(res)))
            .expect("resource checked present")
    } else {
        f(world, None)
    }
}

pub(crate) fn step_op_from_port(op: UIInputStepOp) -> StepOp {
    match op {
        UIInputStepOp::Increment => StepOp::Increment,
        UIInputStepOp::Decrement => StepOp::Decrement,
        UIInputStepOp::PageIncrement => StepOp::PageIncrement,
        UIInputStepOp::PageDecrement => StepOp::PageDecrement,
        UIInputStepOp::Home => StepOp::Home,
        UIInputStepOp::End => StepOp::End,
    }
}

pub(crate) fn history_from_port(step: UIInputHistoryStep) -> HistoryStep {
    match step {
        UIInputHistoryStep::Back => HistoryStep::Back,
        UIInputHistoryStep::Forward => HistoryStep::Forward,
    }
}

pub(crate) fn text_edit_keys_from_port(keys: UIInputTextEditKeys) -> TextEditKeys {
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

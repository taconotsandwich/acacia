//! What input does to an input picker: activating a color or date-like
//! input opens and closes its picker, a pointer drags across a colour area
//! and strips, and the keyboard steps the colour while the picker is open.
//! Each change the user makes to a colour is `input` at the input; the
//! picker publishes `change` when it closes on a pick that differs from what
//! the input opened with. What a date-like input does with its picker and
//! its segments is in [`super::date_field`].

use acacia_ui_api::input_port::{UIInputKeyStep, UIInputPointerFrame, UIInputStepOp};
use acacia_ui_api::{
    UIActionModifiers, UIEventKey, UIFocusDirection, UIPointerButton, UIPointerButtons, UIPopupReason, UIPropertyId,
};

use acacia_ui_mount::action_events::UIActionSink;
use acacia_ui_mount::mounted::{MountedDom, MountedUIInstance};
use acacia_ui_mount::systems::controls::color::{self, ColorNudge};
use acacia_ui_mount::systems::controls::{ControlKind, control_kind, file, nearest_interactive_control, picker};

/// How far one arrow key moves saturation or value.
const ARROW_STEP: f32 = 0.01;
/// How far one Page Up or Page Down turns the hue, in degrees.
const PAGE_HUE_STEP: f32 = 10.0;

/// Open or close the picker of the input `target` activates, or take a
/// click inside an open picker. Answers whether `target` was either.
pub(super) fn invoke(
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: acacia_core::Entity,
    modifiers: UIActionModifiers,
    target: u32,
) -> bool {
    let view = state.view();
    if view.is_picker_node(target) {
        super::date_field::click(state, stream, canvas, modifiers, target);
        return true;
    }
    if let Some(input) = nearest_interactive_control(view, target).filter(|&input| file::is_file(view, input)) {
        file::request_dialog(state, input);
        return true;
    }
    let Some(input) = nearest_interactive_control(view, target).filter(|&input| picker::picks_for(view, input)) else {
        return false;
    };
    if picker::is_open_for(view, input) {
        picker::close(state, stream, canvas, UIPopupReason::Invoke, modifiers);
    } else {
        picker::open(state, stream, canvas, input, modifiers);
    }
    true
}

/// Whether arrow keys belong to `focused` rather than to focus navigation:
/// they do while its picker is open, and a date-like input steps its
/// segments with them.
pub(super) fn claims_arrows(view: MountedDom<'_>, focused: u32) -> bool {
    picker::is_open_for(view, focused) || control_kind(view, focused) == Some(ControlKind::DateTime)
}

/// Drag in the open picker with the held primary pointer: a press on the
/// colour area or a strip grabs it, and each move while held drags it.
/// Answers whether the pointer is dragging in the picker.
pub(super) fn hold(
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: acacia_core::Entity,
    modifiers: UIActionModifiers,
    pointer: &UIInputPointerFrame,
    pressed: u32,
    position: Option<[f32; 2]>,
) -> bool {
    let Some(position) = position else {
        return false;
    };
    let changed = if pointer.down == Some(UIPointerButton::Primary) {
        let Some(grab) = color::grab_at(state, pressed) else {
            return false;
        };
        color::press(state, grab, position)
    } else if color::dragging(state)
        && pointer.buttons.contains(UIPointerButtons::PRIMARY)
        && pointer.delta != [0.0, 0.0]
    {
        color::drag(state, position)
    } else {
        return color::dragging(state);
    };
    if changed && let Some(input) = picker::open_owner(state) {
        picker::push_value_event(
            stream,
            state,
            canvas,
            input,
            UIEventKey::input(UIPropertyId::VALUE),
            modifiers,
        );
    }
    true
}

/// Letting the primary button go ends the drag in the picker.
pub(super) fn release(state: &mut MountedUIInstance, pointer: &UIInputPointerFrame) {
    if pointer.up == Some(UIPointerButton::Primary) || pointer.cancel.is_some() {
        color::release(state);
    }
}

/// Step the colour of the open picker from the keyboard: the arrows move
/// saturation and value, Page Up and Page Down turn the hue.
pub(super) fn keyboard(
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: acacia_core::Entity,
    keyboard: &UIInputKeyStep,
) {
    if let Some(focused) = state.focused_node
        && control_kind(state.view(), focused) == Some(ControlKind::DateTime)
    {
        super::date_field::keyboard(state, stream, canvas, focused, keyboard);
        return;
    }
    let Some(input) = picker::open_owner(state).filter(|&input| state.focused_node == Some(input)) else {
        return;
    };
    let nudge = match (keyboard.navigation, keyboard.step) {
        (Some(UIFocusDirection::Left), _) => ColorNudge::Saturation(-ARROW_STEP),
        (Some(UIFocusDirection::Right), _) => ColorNudge::Saturation(ARROW_STEP),
        (Some(UIFocusDirection::Up), _) => ColorNudge::Value(ARROW_STEP),
        (Some(UIFocusDirection::Down), _) => ColorNudge::Value(-ARROW_STEP),
        (_, Some(UIInputStepOp::PageIncrement)) => ColorNudge::Hue(PAGE_HUE_STEP),
        (_, Some(UIInputStepOp::PageDecrement)) => ColorNudge::Hue(-PAGE_HUE_STEP),
        _ => return,
    };
    if color::nudge(state, nudge) {
        picker::push_value_event(
            stream,
            state,
            canvas,
            input,
            UIEventKey::input(UIPropertyId::VALUE),
            keyboard.modifiers,
        );
    }
}

//! What the keyboard and pointer do to a date-like input.
//!
//! With its picker closed, the arrows move between the input's segments and
//! step the focused one, digits fill it and Backspace or Delete empty it, and
//! Alt with Up or Down opens the picker. With the picker open, the arrows
//! move through its calendar or month grid, or step the time column the
//! keyboard is on, Page Up and Page Down show the month or year before or
//! after, Enter picks what the keyboard is on and closes it, and Alt with Up
//! or Down closes it. A click on a cell picks it. Every edit that changes
//! the value is `input` then `change` at the input, as browsers fire them
//! for these inputs.

use acacia_ui_api::input_port::{UIInputKeyStep, UIInputStepOp, UIInputTextEvent};
use acacia_ui_api::{UIActionModifiers, UIEventKey, UIFocusDirection, UIPopupReason, UIPropertyId};

use acacia_ui_mount::action_events::UIActionSink;
use acacia_ui_mount::mounted::MountedUIInstance;
use acacia_ui_mount::systems::controls::calendar::{self, CalendarClick, CalendarMove};
use acacia_ui_mount::systems::controls::date_field;
use acacia_ui_mount::systems::controls::date_time::DateKind;
use acacia_ui_mount::systems::controls::picker;

/// Publish `input`'s value as changed by the user: `input`, then `change`.
fn changed(
    mut stream: Option<&mut UIActionSink<'_>>,
    state: &MountedUIInstance,
    canvas: acacia_core::Entity,
    input: u32,
    modifiers: UIActionModifiers,
) {
    for key in [
        UIEventKey::input(UIPropertyId::VALUE),
        UIEventKey::change(UIPropertyId::VALUE),
    ] {
        picker::push_value_event(stream.as_deref_mut(), state, canvas, input, key, modifiers);
    }
}

/// Take a click on `node` inside the open picker of a date-like input.
pub(super) fn click(
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: acacia_core::Entity,
    modifiers: UIActionModifiers,
    node: u32,
) {
    let Some(input) = picker::open_owner(state) else {
        return;
    };
    if let CalendarClick::Picked { changed: moved, close } = calendar::click(state, node) {
        if moved {
            changed(stream.as_deref_mut(), state, canvas, input, modifiers);
        }
        if close {
            picker::close(state, stream, canvas, UIPopupReason::Invoke, modifiers);
        }
    }
}

/// Route one step's keys to the focused date-like `input`.
pub(super) fn keyboard(
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: acacia_core::Entity,
    input: u32,
    keyboard: &UIInputKeyStep,
) {
    if state.is_disabled(input) {
        return;
    }
    let modifiers = keyboard.modifiers;
    let open = picker::is_open_for(state.view(), input);
    if matches!(
        keyboard.alt_navigation,
        Some(UIFocusDirection::Up | UIFocusDirection::Down)
    ) {
        if open {
            picker::close(state, stream, canvas, UIPopupReason::Invoke, modifiers);
        } else {
            picker::open(state, stream, canvas, input, modifiers);
        }
        return;
    }
    if open {
        picker_keys(state, stream, canvas, input, keyboard);
        return;
    }
    let start = date_field::step_start(state.view(), input);
    let mut moved = false;
    match keyboard.navigation {
        Some(UIFocusDirection::Left) => moved |= date_field::edit(state, input, |field| _ = field.move_active(-1)),
        Some(UIFocusDirection::Right) => moved |= date_field::edit(state, input, |field| _ = field.move_active(1)),
        Some(UIFocusDirection::Up) => moved |= date_field::edit(state, input, |field| field.step(1, start)),
        Some(UIFocusDirection::Down) => moved |= date_field::edit(state, input, |field| field.step(-1, start)),
        _ => {}
    }
    if keyboard.edit_keys.backspace || keyboard.edit_keys.delete {
        moved |= date_field::edit(state, input, |field| field.clear());
    }
    for event in &keyboard.text_events {
        let (UIInputTextEvent::Committed(text) | UIInputTextEvent::KeyText(text)) = event else {
            continue;
        };
        for digit in text.chars().filter_map(|typed| typed.to_digit(10)) {
            moved |= date_field::edit(state, input, |field| field.type_digit(digit));
        }
    }
    if moved {
        changed(stream, state, canvas, input, modifiers);
    }
}

/// Move through, step or pick in the open picker of `input`.
fn picker_keys(
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: acacia_core::Entity,
    input: u32,
    keyboard: &UIInputKeyStep,
) {
    let modifiers = keyboard.modifiers;
    if keyboard.submit {
        if calendar::choose_active(state) == Some(true) {
            changed(stream.as_deref_mut(), state, canvas, input, modifiers);
        }
        picker::close(state, stream, canvas, UIPopupReason::Invoke, modifiers);
        return;
    }
    let time = DateKind::of(state.view(), input) == Some(DateKind::Time);
    let by = match (keyboard.navigation, keyboard.step) {
        (Some(UIFocusDirection::Left), _) if time => CalendarMove::Unit(-1),
        (Some(UIFocusDirection::Right), _) if time => CalendarMove::Unit(1),
        (Some(UIFocusDirection::Up), _) if time => CalendarMove::Time(1),
        (Some(UIFocusDirection::Down), _) if time => CalendarMove::Time(-1),
        (Some(UIFocusDirection::Left), _) => CalendarMove::Cells(-1),
        (Some(UIFocusDirection::Right), _) => CalendarMove::Cells(1),
        (Some(UIFocusDirection::Up), _) => CalendarMove::Rows(-1),
        (Some(UIFocusDirection::Down), _) => CalendarMove::Rows(1),
        (_, Some(UIInputStepOp::PageIncrement)) => CalendarMove::Pages(-1),
        (_, Some(UIInputStepOp::PageDecrement)) => CalendarMove::Pages(1),
        _ => return,
    };
    if calendar::move_active(state, by) {
        changed(stream, state, canvas, input, modifiers);
    }
}

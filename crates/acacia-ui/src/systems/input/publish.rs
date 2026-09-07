//! What routing publishes, and the one act a published invocation performs.
//!
//! Every reading of input in this module ends the same way: an action is put
//! on the stream with the facts of the pointer that caused it, and a native
//! control is left in the state the action says it now has. Those endings are
//! shared -- a click, a tap, a drag and a platform client's invoke request all
//! reach them -- so they live apart from the frame-by-frame reading that
//! decides which of them a frame means.

use acacia_ui_api::{
    UiActionCommand, UiActionModifiers, UiActionPayloadData, UiActionScroll, UiOptionElementId,
    UiOptionValue, UiPointerButton, UiPointerFacts, UiValue, UiValueData,
};

use super::frame::PointerFrame;
use super::*;

/// The pointer facts one action reports: the identity, kind and pressure the
/// window reported for this pointer, in logical window units.
pub(super) fn pointer_facts(
    pointer: &PointerFrame,
    button: UiPointerButton,
    delta: [f32; 2],
) -> UiPointerFacts {
    UiPointerFacts {
        pointer: pointer.pointer,
        pointer_type: pointer.pointer_type,
        button,
        buttons: pointer.buttons,
        window_x: pointer.position[0],
        window_y: pointer.position[1],
        delta_x: delta[0],
        delta_y: delta[1],
        pressure: pointer.pressure,
    }
}

pub(super) fn keyboard_target(
    state: &MountedUiInstance,
    keyboard: &super::frame::KeyboardFrame,
) -> Option<u32> {
    if keyboard.modifiers != UiActionModifiers::default()
        || !keyboard
            .chords
            .iter()
            .any(|key| key.eq_ignore_ascii_case("Enter") || key.eq_ignore_ascii_case("Space"))
    {
        return None;
    }
    let target = state.focused_node?;
    (matches!(
        control_kind(state.view(), target),
        Some(ControlKind::Button | ControlKind::Toggle)
    ) && !is_within_disabled_control(state.view(), target)
        && state.view().is_displayed(target))
    .then_some(target)
}

/// Apply the shared control and popup behavior for pointer, keyboard, and accessibility invocation.
pub(super) fn invoke(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionStream>,
    canvas: acacia_core::Entity,
    window: acacia_window::WindowId,
    modifiers: UiActionModifiers,
    target: u32,
) {
    // The authored `data-action` name is the semantic command an invocation
    // stands for. It is published as its own action, so a consumer reads the
    // command it subscribed to rather than re-deriving it from the pointer.
    if let Some(action) = crate::action_id_for_node(state.dom(), target) {
        push_ui_action(
            stream.as_deref_mut(),
            canvas,
            UiActionSource::new(state, target),
            window,
            UiActionKind::Command,
            modifiers,
            UiActionPayloadData::Command(UiActionCommand {
                action,
                argument: UiOptionValue::none(),
            }),
        );
    }
    // A popup submitted or cancelled by what was invoked inside it says so and
    // then goes, which is the whole of what invoking a dialog's buttons does.
    if super::popup::submit_or_cancel(state, stream.as_deref_mut(), canvas, modifiers, target) {
        return;
    }
    // Native toggle: invoking a two-state control flips it.
    let Some(control) = nearest_interactive_control(state.view(), target) else {
        return;
    };
    if control_kind(state.view(), control) != Some(ControlKind::Toggle) {
        return;
    }
    let checked = controls::toggle_checked(state, control);
    push_ui_action(
        stream,
        canvas,
        UiActionSource::new(state, control),
        window,
        UiActionKind::ValueChanged,
        modifiers,
        UiActionPayloadData::Value(UiValue::boolean(checked)),
    );
}

/// Publish the blur/focus pair one focus move produces. Each side names the
/// other, so a consumer sees where focus went without correlating two frames.
pub(crate) fn push_focus_change(
    mut stream: Option<&mut UiActionStream>,
    canvas: acacia_core::Entity,
    window: acacia_window::WindowId,
    modifiers: UiActionModifiers,
    previous: Option<UiActionSource>,
    next: Option<UiActionSource>,
) {
    // Each side names the other by the handle the instance already minted for
    // it, so the pair is consistent without asking anything else who that node
    // is.
    let related = |source: Option<UiActionSource>| match source {
        Some(source) => UiOptionElementId::some(source.element),
        None => UiOptionElementId::none(),
    };
    if let Some(previous) = previous {
        push_ui_action(
            stream.as_deref_mut(),
            canvas,
            previous,
            window,
            UiActionKind::Blur,
            modifiers,
            UiActionPayloadData::Focus(related(next)),
        );
    }
    if let Some(next) = next {
        push_ui_action(
            stream.as_deref_mut(),
            canvas,
            next,
            window,
            UiActionKind::Focus,
            modifiers,
            UiActionPayloadData::Focus(related(previous)),
        );
    }
}

/// Publish what one box took from a scroll.
///
/// A wheel, a pan, a scrollbar, a stepping key and a scroll into view all end
/// up here, so what reaches a consumer is the pixels a box moved by rather than
/// the movement something asked of it -- and a programmatic scroll is reported
/// the way a person's is, as every other programmatic move already is.
pub(crate) fn push_scroll(
    stream: Option<&mut UiActionStream>,
    canvas: acacia_core::Entity,
    source: UiActionSource,
    window: acacia_window::WindowId,
    modifiers: UiActionModifiers,
    delta: [f32; 2],
) {
    push_ui_action(
        stream,
        canvas,
        source,
        window,
        UiActionKind::Scroll,
        modifiers,
        UiActionPayloadData::Scroll(UiActionScroll {
            delta_x: delta[0],
            delta_y: delta[1],
        }),
    );
}

/// Publish a control's new numeric value.
pub(super) fn push_number_changed(
    stream: Option<&mut UiActionStream>,
    canvas: acacia_core::Entity,
    source: UiActionSource,
    window: acacia_window::WindowId,
    modifiers: UiActionModifiers,
    value: f32,
) {
    push_ui_action(
        stream,
        canvas,
        source,
        window,
        UiActionKind::ValueChanged,
        modifiers,
        UiActionPayloadData::Value(UiValue::new(UiValueData::Number(f64::from(value)))),
    );
}

/// Publish a control's new text. The text is copied into the producing frame's
/// arena; a frame whose arena is full publishes no action rather than one
/// naming bytes it does not hold.
pub(super) fn push_text_changed(
    stream: &mut UiActionStream,
    canvas: acacia_core::Entity,
    source: UiActionSource,
    window: acacia_window::WindowId,
    modifiers: UiActionModifiers,
    text: &str,
) {
    let Some(text) = stream.push_text(text) else {
        return;
    };
    push_ui_action(
        Some(stream),
        canvas,
        source,
        window,
        UiActionKind::TextChanged,
        modifiers,
        UiActionPayloadData::Text(text),
    );
}

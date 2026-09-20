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
) -> Option<(u32, UiActionModifiers)> {
    let row = state
        .focused_node
        .and_then(|node| state.collection_focus_at(node))
        .is_some_and(|focus| focus.local == 0);
    let press = keyboard.chords.iter().find(|key| {
        (key.modifiers == UiActionModifiers::EMPTY || row)
            && !key.modifiers.contains(UiActionModifiers::ALT)
            && (key.key.eq_ignore_ascii_case("Enter") || key.key.eq_ignore_ascii_case("Space"))
    })?;
    let target = state.focused_node?;
    ((state.collection_focus_at(target).is_some()
        || state.table_column(target).is_some()
        || matches!(
            control_kind(state.view(), target),
            Some(
                ControlKind::Button
                    | ControlKind::Toggle
                    | ControlKind::Radio
                    | ControlKind::Tab
                    | ControlKind::FoldoutHeader
                    | ControlKind::SplitView
            )
        ))
        && !is_within_disabled_control(state.view(), target)
        && state.view().is_displayed(target))
    .then_some((target, press.modifiers))
}

pub(super) fn invoke_pointer(
    state: &mut MountedUiInstance,
    stream: Option<&mut UiActionStream>,
    canvas: acacia_core::Entity,
    window: acacia_window::WindowId,
    modifiers: UiActionModifiers,
    target: u32,
) {
    if controls::split::is_split(state.view(), target) {
        return;
    }
    invoke(state, stream, canvas, window, modifiers, target);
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
    if control_kind(state.view(), target) == Some(ControlKind::TextInput) {
        return;
    }
    // The authored `data-action` name is the semantic command an invocation
    // stands for. It is published as its own action, so a consumer reads the
    // command it subscribed to rather than re-deriving it from the pointer.
    if let Some((owner, action)) = crate::presentation::action_owner_for_node(state.dom(), target) {
        push_ui_action(
            stream.as_deref_mut(),
            canvas,
            UiActionSource::new(state, owner),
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
    if let Some((header, ascending)) = state.sort_table_column(target) {
        push_ui_action(
            stream,
            canvas,
            UiActionSource::new(state, header),
            window,
            UiActionKind::ValueChanged,
            modifiers,
            UiActionPayloadData::Value(UiValue::boolean(ascending)),
        );
        return;
    }
    super::collection::select(
        state,
        stream.as_deref_mut(),
        canvas,
        modifiers,
        target,
        false,
    );
    if super::tree::invoke(state, target) {
        if let Some((view, item)) = state.tree_item(target) {
            let root = state
                .collections
                .projection(view)
                .expect("projected tree")
                .items[item]
                .root;
            let expanded = state.nodes[root as usize].item_expanded.unwrap_or(false);
            tree_expansion(state, stream, canvas, window, modifiers, root, expanded);
        }
        return;
    }
    // Native toggle: invoking a two-state control flips it.
    let Some(control) = nearest_interactive_control(state.view(), target) else {
        return;
    };
    if super::select::invoke(state, stream.as_deref_mut(), canvas, modifiers, control) {
        return;
    }
    match control_kind(state.view(), control) {
        // Native toggle: invoking a two-state control flips it.
        Some(ControlKind::Toggle) => {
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
        // Native radio: invoking one takes the group from whichever member had
        // it. What changed is the group's one value, so that is what is
        // published -- once, however many members the reduction turned off.
        Some(ControlKind::Radio) => select_radio(state, stream, canvas, window, modifiers, control),
        Some(ControlKind::Tab | ControlKind::FoldoutHeader | ControlKind::SplitView) => {
            if let Some((owner, value)) = controls::panels::invoke(state, control) {
                if let Some(stream) = stream {
                    let value = match value {
                        crate::UiBindingValue::Boolean(value) => UiValue::boolean(value),
                        crate::UiBindingValue::Number(value) => {
                            UiValue::new(UiValueData::Number(value))
                        }
                        crate::UiBindingValue::Text(value) => {
                            let Some(text) = stream.push_text(&value) else {
                                return;
                            };
                            UiValue::text(text)
                        }
                        _ => return,
                    };
                    push_ui_action(
                        Some(stream),
                        canvas,
                        UiActionSource::new(state, owner),
                        window,
                        UiActionKind::ValueChanged,
                        modifiers,
                        UiActionPayloadData::Value(value),
                    );
                }
            }
        }
        _ => {}
    }
}

/// Publish the expansion changed by the shared tree input reducer.
pub(super) fn tree_expansion(
    state: &MountedUiInstance,
    stream: Option<&mut UiActionStream>,
    canvas: acacia_core::Entity,
    window: WindowId,
    modifiers: UiActionModifiers,
    root: u32,
    expanded: bool,
) {
    push_ui_action(
        stream,
        canvas,
        UiActionSource::new(state, root),
        window,
        UiActionKind::ValueChanged,
        modifiers,
        UiActionPayloadData::Value(UiValue::boolean(expanded)),
    );
}

/// Reduce a radio's group and publish the value it now holds.
///
/// The value text is copied into the producing frame's arena; a frame whose
/// arena is full publishes no action rather than one naming bytes it does not
/// hold, which is the rule every payload with text follows.
fn select_radio(
    state: &mut MountedUiInstance,
    stream: Option<&mut UiActionStream>,
    canvas: acacia_core::Entity,
    window: acacia_window::WindowId,
    modifiers: UiActionModifiers,
    control: u32,
) {
    let Some((group, value)) = controls::select_radio(state, control) else {
        return;
    };
    let Some(stream) = stream else {
        return;
    };
    let Some(text) = stream.push_text(&value) else {
        return;
    };
    push_ui_action(
        Some(stream),
        canvas,
        UiActionSource::new(state, group),
        window,
        UiActionKind::ValueChanged,
        modifiers,
        UiActionPayloadData::Value(UiValue::text(text)),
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
    let related = |source: Option<&UiActionSource>| match source {
        Some(source) => UiOptionElementId::some(source.element),
        None => UiOptionElementId::none(),
    };
    let previous_element = related(previous.as_ref());
    let next_element = related(next.as_ref());
    if let Some(previous) = previous {
        push_ui_action(
            stream.as_deref_mut(),
            canvas,
            previous,
            window,
            UiActionKind::Blur,
            modifiers,
            UiActionPayloadData::Focus(next_element),
        );
    }
    if let Some(next) = next {
        push_ui_action(
            stream,
            canvas,
            next,
            window,
            UiActionKind::Focus,
            modifiers,
            UiActionPayloadData::Focus(previous_element),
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

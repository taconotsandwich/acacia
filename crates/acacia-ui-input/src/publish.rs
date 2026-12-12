//! What routing publishes, and the one act a published invocation performs.
//!
//! Every reading of input in this module ends the same way: an action is put
//! on the stream with the facts of the pointer that caused it, and a native
//! control is left in the state the action says it now has. Those endings are
//! shared -- a click, a tap, a drag and a platform client's invoke request all
//! reach them -- so they live apart from the frame-by-frame reading that
//! decides which of them a frame means.

use acacia_ui_api::{
    UiActionCommand, UiActionId, UiActionModifiers, UiActionPayloadData, UiOptionValue, UiPointerButton,
    UiPointerFacts, UiValue, UiValueData,
};
use acacia_ui_mount::mounted::interaction::{DefaultAction, PointerActivation};
use acacia_ui_mount::popup::authored;

use super::*;

/// The custom `--<name>` command declared on `node` (authored or written at
/// runtime), if any. Its id is that of the whole command, `--` included, as
/// a `CommandEvent`'s `command` is (HTML §4.10.6), so a custom command never
/// shares an id with a built-in one of the same name.
pub(super) fn command_action_at(view: MountedDom<'_>, node: u32) -> Option<UiActionId> {
    let command = view.value(node, "command")?.trim();
    command
        .strip_prefix("--")
        .is_some_and(|name| !name.is_empty())
        .then(|| UiActionId::from_name(command))
}

/// The pointer facts one action reports: the identity, kind and pressure the
/// window reported for this pointer, in logical window units.
pub(super) fn pointer_facts(pointer: &UiInputPointerFrame, button: UiPointerButton, delta: [f32; 2]) -> UiPointerFacts {
    pointer.facts(button, delta)
}

/// The element this step's keys activate, and the modifiers they carry.
///
/// HTML activates a link on Enter alone, a button on Enter as it goes down
/// and on Space as it comes back up, and the other controls as either goes
/// down. Space going down on a button is remembered so its release, on that
/// button, is the activation.
pub(super) fn keyboard_target(
    state: &mut MountedUiInstance,
    keyboard: &UiInputKeyStep,
) -> Option<(u32, UiActionModifiers)> {
    let space_released = keyboard
        .key_event
        .as_ref()
        .is_some_and(|key| key.key == "Space" && key.phase == UiEventPhase::End);
    if space_released
        && let Some(armed) = state.space_activation.take()
        && state.focused_node == Some(armed)
        && activatable_by_keys(state, armed)
    {
        return Some((armed, keyboard.modifiers));
    }
    let row = state
        .focused_node
        .and_then(|node| state.collection_focus_at(node))
        .is_some_and(|focus| focus.local == 0);
    if !keyboard.submit_activate
        || !(keyboard.modifiers == UiActionModifiers::EMPTY || row)
        || keyboard.modifiers.contains(UiActionModifiers::ALT)
    {
        return None;
    }
    let target = state.focused_node?;
    if !activatable_by_keys(state, target) {
        return None;
    }
    let view = state.view();
    if controls::is_link(view, target) && control_kind(view, target).is_none() {
        return keyboard.submit.then_some((target, keyboard.modifiers));
    }
    if !keyboard.submit && control_kind(view, target) == Some(ControlKind::Button) {
        state.space_activation = Some(target);
        return None;
    }
    Some((target, keyboard.modifiers))
}

/// Whether the keys may activate `target`: a control that answers to them, a
/// link, a collection row or column, or an element carrying a command, while
/// it is enabled and shown.
fn activatable_by_keys(state: &MountedUiInstance, target: u32) -> bool {
    let view = state.view();
    let activatable = match control_kind(view, target) {
        Some(
            ControlKind::Button
            | ControlKind::Toggle
            | ControlKind::Radio
            | ControlKind::Tab
            | ControlKind::Disclosure
            | ControlKind::SplitView
            | ControlKind::Color
            | ControlKind::File,
        ) => true,
        Some(_) => false,
        None => controls::is_link(view, target) || controls::nearest_activatable_ancestor(view, target) == Some(target),
    };
    (state.collection_focus_at(target).is_some() || state.table_column(target).is_some() || activatable)
        && !is_within_disabled_control(view, target)
        && view.is_displayed(target)
}

/// What a submit or reset button with a form owner does to that form (HTML
/// §4.10.6): a submit button reports `submit` at the form, naming the
/// button's own command when it has one, and a reset button reports `reset`
/// there and, unless a listener cancels it, puts the form's controls back as
/// they were written. Answers whether `button` was one.
fn submit_or_reset_form(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionSink<'_>>,
    canvas: acacia_core::Entity,
    window: acacia_window::WindowId,
    modifiers: UiActionModifiers,
    button: u32,
) -> bool {
    let view = state.view();
    let Some(form) = controls::form::owner(view, button) else {
        return false;
    };
    if controls::form::is_reset_button(view, button) {
        push_form_reset(state, stream.as_deref_mut(), canvas, window, modifiers, form);
        match stream.as_deref().and_then(UiActionSink::pending_default) {
            Some(event) => {
                let form = state.identify(form);
                default_action::hold(state, event, modifiers, DefaultAction::ResetForm { form });
            }
            None => {
                controls::form::reset(state, form);
            }
        }
        return true;
    }
    if !controls::form::is_submit_button(view, button) {
        return false;
    }
    let action = command_action_at(view, button).unwrap_or(UiActionId::ZERO);
    push_form_submit(state, stream, canvas, window, modifiers, form, action);
    true
}

/// Report `submit` at `form`, carrying `action`: the command of the button
/// that submitted it, or none when the form submitted itself.
pub(super) fn push_form_submit(
    state: &MountedUiInstance,
    stream: Option<&mut UiActionSink<'_>>,
    canvas: acacia_core::Entity,
    window: acacia_window::WindowId,
    modifiers: UiActionModifiers,
    form: u32,
    action: UiActionId,
) {
    push_ui_event(
        state,
        stream,
        canvas,
        UiActionSource::new(state, form),
        window,
        UiEventId::Submit.at(UiEventPhase::End),
        modifiers,
        UiActionPayloadData::Command(UiActionCommand {
            action,
            argument: UiOptionValue::none(),
        }),
    );
}

/// Report `reset` at `form` as it is reset (HTML §4.10.21.4).
fn push_form_reset(
    state: &MountedUiInstance,
    stream: Option<&mut UiActionSink<'_>>,
    canvas: acacia_core::Entity,
    window: acacia_window::WindowId,
    modifiers: UiActionModifiers,
    form: u32,
) {
    push_ui_event(
        state,
        stream,
        canvas,
        UiActionSource::new(state, form),
        window,
        UiEventId::Reset.at(UiEventPhase::End),
        modifiers,
        UiActionPayloadData::None,
    );
}

/// Report `click` at `target` for an activation by keys or assistive
/// technology. HTML fires it as a synthetic click: no pointer and no button,
/// at no position, with a `detail` (click count) of 0.
fn push_synthetic_click(
    state: &MountedUiInstance,
    stream: Option<&mut UiActionSink<'_>>,
    canvas: acacia_core::Entity,
    window: acacia_window::WindowId,
    modifiers: UiActionModifiers,
    target: u32,
) {
    let facts = UiPointerFacts {
        pointer: acacia_ui_api::UiPointerId::ZERO,
        pointer_type: acacia_ui_api::UiPointerType::Mouse,
        button: UiPointerButton::None,
        buttons: acacia_ui_api::UiPointerButtons::EMPTY,
        window_x: 0.0,
        window_y: 0.0,
        delta_x: 0.0,
        delta_y: 0.0,
        pressure: acacia_ui_api::UiUnitScalar::ZERO,
        click_count: 0,
    };
    acacia_ui_mount::systems::push_node_event(
        stream,
        state,
        canvas,
        target,
        window,
        UiEventId::Click.at(UiEventPhase::End),
        modifiers,
        UiActionPayloadData::Pointer(facts),
    );
}

/// Activate `target` as keys and assistive technology do: report a synthetic
/// `click` at it when HTML fires one, then run its activation behaviour, or
/// hold it while a listener of that `click` may cancel it.
#[allow(clippy::too_many_arguments)]
pub(super) fn activate_without_pointer(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionSink<'_>>,
    canvas: acacia_core::Entity,
    window: acacia_window::WindowId,
    modifiers: UiActionModifiers,
    target: u32,
    click: bool,
    select_host: Option<&mut super::select::SelectMenuHost<'_>>,
) {
    if click {
        push_synthetic_click(state, stream.as_deref_mut(), canvas, window, modifiers, target);
        if let Some(event) = stream.as_deref().and_then(UiActionSink::pending_default) {
            default_action::hold_activation(state, event, modifiers, target, None);
            return;
        }
    }
    invoke(state, stream, canvas, window, modifiers, target, select_host);
}

/// Whether HTML activates `target` by firing `click` at it: a button, a
/// checkbox, a radio, a summary or a link. Rows, columns and elements that
/// only carry a command are Acacia's own and activate without one.
pub(super) fn clicks_when_activated(view: MountedDom<'_>, target: u32) -> bool {
    match control_kind(view, target) {
        Some(ControlKind::Button | ControlKind::Toggle | ControlKind::Radio | ControlKind::Disclosure) => true,
        Some(_) => false,
        None => controls::is_link(view, target),
    }
}

fn invoke_text_input(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionSink<'_>>,
    canvas: acacia_core::Entity,
    window: acacia_window::WindowId,
    modifiers: UiActionModifiers,
    target: u32,
    modality: focus::UiFocusModality,
) {
    if focus::is_focusable(state.view(), target)
        && focus::may_take(state.view(), Some(target))
        && let Some(previous) = focus::seat_focus(state, Some(target), modality)
    {
        focus::flush_field_commit(state, stream.as_deref_mut(), canvas, window, modifiers);
        focus::push_focus_change(
            state,
            stream,
            canvas,
            window,
            modifiers,
            previous.map(|node| UiActionSource::new(state, node)),
            Some(UiActionSource::new(state, target)),
        );
    }
    if modality == focus::UiFocusModality::Keyboard && state.focused_node == Some(target) {
        controls::field_edit::apply_op(state, target, acacia_ui_text::TextFieldOp::SelectAll);
    }
}

/// Whether a pointer click at `target` goes on to activate it, rather than
/// stopping at a split's divider or a tree row's disclosure.
pub(super) fn pointer_reaches_activation(state: &MountedUiInstance, target: u32, pointer: PointerActivation) -> bool {
    !controls::split::is_split(state.view(), target)
        && !pointer.pressed_disclosure
        && pointer
            .position
            .and_then(|point| super::tree::disclosure(state, target, point))
            .is_none()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn invoke_pointer(
    state: &mut MountedUiInstance,
    stream: Option<&mut UiActionSink<'_>>,
    canvas: acacia_core::Entity,
    window: acacia_window::WindowId,
    modifiers: UiActionModifiers,
    target: u32,
    pointer: PointerActivation,
    select_host: Option<&mut super::select::SelectMenuHost<'_>>,
    pre_activated: bool,
) -> bool {
    let PointerActivation {
        position,
        pressed_disclosure,
    } = pointer;
    if controls::split::is_split(state.view(), target) {
        return false;
    }
    let disclosure = position.and_then(|point| super::tree::disclosure(state, target, point));
    if disclosure.is_some() != pressed_disclosure {
        return false;
    }
    if let Some(root) = disclosure {
        if let Some(expanded) = super::tree::invoke(state, root) {
            tree_expansion(state, stream, canvas, window, modifiers, root, expanded);
        }
        return false;
    }
    let target = controls::label::activatable_target(state.view(), target).unwrap_or(target);
    if control_kind(state.view(), target) == Some(ControlKind::TextInput) {
        invoke_text_input(
            state,
            stream,
            canvas,
            window,
            modifiers,
            target,
            focus::UiFocusModality::Pointer,
        );
        return true;
    }
    activate(
        state,
        stream,
        canvas,
        window,
        modifiers,
        target,
        select_host,
        pre_activated,
    );
    true
}

/// Apply the shared control and popup behavior for pointer, keyboard, and accessibility invocation.
pub(super) fn invoke(
    state: &mut MountedUiInstance,
    stream: Option<&mut UiActionSink<'_>>,
    canvas: acacia_core::Entity,
    window: acacia_window::WindowId,
    modifiers: UiActionModifiers,
    target: u32,
    select_host: Option<&mut super::select::SelectMenuHost<'_>>,
) {
    activate(state, stream, canvas, window, modifiers, target, select_host, false);
}

/// [`invoke`], for a click whose checkbox or radio was `pre_activated`: its
/// checkedness already changed as the click was dispatched, so activating it
/// reports that change instead of making it.
#[allow(clippy::too_many_arguments)]
pub(super) fn activate(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionSink<'_>>,
    canvas: acacia_core::Entity,
    window: acacia_window::WindowId,
    modifiers: UiActionModifiers,
    target: u32,
    select_host: Option<&mut super::select::SelectMenuHost<'_>>,
    pre_activated: bool,
) {
    let activatable = controls::nearest_activatable_ancestor(state.view(), target);
    if activatable.is_some_and(|owner| is_within_disabled_control(state.view(), owner)) {
        return;
    }
    if super::picker::invoke(state, stream.as_deref_mut(), canvas, modifiers, target) {
        return;
    }
    if let Some(owner) = activatable
        && control_kind(state.view(), owner) == Some(ControlKind::TextInput)
    {
        invoke_text_input(
            state,
            stream,
            canvas,
            window,
            modifiers,
            owner,
            focus::UiFocusModality::Keyboard,
        );
        return;
    }
    // The nearest activatable ancestor's `command="--<name>"` is the semantic
    // command an invocation stands for. When `commandfor` is also present it
    // targets that element; otherwise the invoker itself owns the action.
    if let Some(owner) = activatable
        && let Some(action) = command_action_at(state.view(), owner)
    {
        let command_target = if state
            .view()
            .value(owner, authored::COMMAND_FOR)
            .is_some_and(|v| !v.trim().is_empty())
        {
            authored::invoker_target(state, owner, authored::COMMAND_FOR)
        } else {
            Some(owner)
        };
        if let Some(command_target) = command_target {
            push_ui_event(
                state,
                stream.as_deref_mut(),
                canvas,
                UiActionSource::new(state, command_target),
                window,
                UiEventId::Command.at(UiEventPhase::End),
                modifiers,
                UiActionPayloadData::Command(UiActionCommand {
                    action,
                    argument: UiOptionValue::none(),
                }),
            );
        }
    }
    if super::popup::invoke_command(state, stream.as_deref_mut(), canvas, modifiers, target) {
        return;
    }
    if let Some(button) = activatable
        && submit_or_reset_form(state, stream.as_deref_mut(), canvas, window, modifiers, button)
    {
        return;
    }
    // A popup submitted or cancelled by what was invoked inside it says so and
    // then goes, which is the whole of what invoking a dialog's buttons does.
    if super::popup::submit_or_cancel(state, stream.as_deref_mut(), canvas, modifiers, target) {
        return;
    }
    if let Some((header, ascending)) = state.sort_table_column(target) {
        push_ui_event(
            state,
            stream,
            canvas,
            UiActionSource::new(state, header),
            window,
            UiEventKey::change(UiPropertyId::VALUE),
            modifiers,
            UiActionPayloadData::Value(UiValue::boolean(ascending)),
        );
        return;
    }
    super::collection::select(state, stream.as_deref_mut(), canvas, modifiers, target, false);
    // Native toggle: invoking a two-state control flips it.
    let Some(control) = nearest_interactive_control(state.view(), target) else {
        return;
    };
    if activatable.is_some_and(|owner| owner != control) {
        return;
    }
    if super::select::invoke(state, stream.as_deref_mut(), canvas, modifiers, control, select_host) {
        return;
    }
    match control_kind(state.view(), control) {
        // Native toggle: invoking a two-state control flips it.
        Some(ControlKind::Toggle) => {
            let checked = if pre_activated {
                state.is_checked(control)
            } else {
                controls::toggle_checked(state, control)
            };
            let source = UiActionSource::new(state, control);
            push_ui_event(
                state,
                stream.as_deref_mut(),
                canvas,
                source.clone(),
                window,
                UiEventKey::input(UiPropertyId::VALUE),
                modifiers,
                UiActionPayloadData::Value(UiValue::boolean(checked)),
            );
            push_ui_event(
                state,
                stream,
                canvas,
                source,
                window,
                UiEventKey::change(UiPropertyId::VALUE),
                modifiers,
                UiActionPayloadData::Value(UiValue::boolean(checked)),
            );
        }
        // Native radio: invoking one takes the group from whichever member had
        // it. What changed is the group's one value, so that is what is
        // published -- once, however many members the reduction turned off.
        Some(ControlKind::Radio) if pre_activated => {
            let value = state.view().value(control, "value").unwrap_or("on").to_owned();
            report_radio(state, stream, canvas, window, modifiers, control, &value);
        }
        Some(ControlKind::Radio) => select_radio(state, stream, canvas, window, modifiers, control),
        Some(ControlKind::Tab | ControlKind::Disclosure | ControlKind::SplitView) => {
            if let Some((owner, value)) = controls::panels::invoke(state, control) {
                if let Some(stream) = stream.as_deref_mut() {
                    let value = if let Some(value) = value.as_bool() {
                        Some(UiValue::boolean(value))
                    } else if let Some(value) = value.as_number() {
                        Some(UiValue::new(UiValueData::Number(value)))
                    } else if let Some(value) = value.as_text() {
                        stream.push_text(value).map(UiValue::text)
                    } else {
                        None
                    };
                    if let Some(value) = value {
                        push_ui_event(
                            state,
                            Some(stream),
                            canvas,
                            UiActionSource::new(state, owner),
                            window,
                            UiEventKey::change(UiPropertyId::VALUE),
                            modifiers,
                            UiActionPayloadData::Value(value),
                        );
                    }
                }
                controls::panels::flush_toggle_events(state, stream, canvas, modifiers);
            }
        }
        _ => {}
    }
}

/// Publish the expansion changed by the shared tree input reducer.
pub(super) fn tree_expansion(
    state: &MountedUiInstance,
    stream: Option<&mut UiActionSink<'_>>,
    canvas: acacia_core::Entity,
    window: WindowId,
    modifiers: UiActionModifiers,
    root: u32,
    expanded: bool,
) {
    push_ui_event(
        state,
        stream,
        canvas,
        UiActionSource::new(state, root),
        window,
        UiEventKey::change(UiPropertyId::VALUE),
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
    stream: Option<&mut UiActionSink<'_>>,
    canvas: acacia_core::Entity,
    window: acacia_window::WindowId,
    modifiers: UiActionModifiers,
    control: u32,
) {
    let Some((group, value)) = controls::select_radio(state, control) else {
        return;
    };
    report_radio(state, stream, canvas, window, modifiers, group, &value);
}

/// Publish the value a radio group took when `group` was checked: `input`,
/// then `change`, once however many members went off.
fn report_radio(
    state: &MountedUiInstance,
    stream: Option<&mut UiActionSink<'_>>,
    canvas: acacia_core::Entity,
    window: acacia_window::WindowId,
    modifiers: UiActionModifiers,
    group: u32,
    value: &str,
) {
    let Some(stream) = stream else {
        return;
    };
    let Some(text) = stream.push_text(value) else {
        return;
    };
    let source = UiActionSource::new(state, group);
    push_ui_event(
        state,
        Some(stream),
        canvas,
        source.clone(),
        window,
        UiEventKey::input(UiPropertyId::VALUE),
        modifiers,
        UiActionPayloadData::Value(UiValue::text(text)),
    );
    push_ui_event(
        state,
        Some(stream),
        canvas,
        source,
        window,
        UiEventKey::change(UiPropertyId::VALUE),
        modifiers,
        UiActionPayloadData::Value(UiValue::text(text)),
    );
}

/// Publish a control's live numeric edit (`input`).
pub(super) fn push_number_input(
    state: &MountedUiInstance,
    stream: Option<&mut UiActionSink<'_>>,
    canvas: acacia_core::Entity,
    source: UiActionSource,
    window: acacia_window::WindowId,
    modifiers: UiActionModifiers,
    value: f32,
) {
    push_ui_event(
        state,
        stream,
        canvas,
        source,
        window,
        UiEventKey::input(UiPropertyId::VALUE),
        modifiers,
        UiActionPayloadData::Value(UiValue::new(UiValueData::Number(f64::from(value)))),
    );
}

/// Publish a control's committed numeric value (`change`).
pub(super) fn push_number_changed(
    state: &MountedUiInstance,
    stream: Option<&mut UiActionSink<'_>>,
    canvas: acacia_core::Entity,
    source: UiActionSource,
    window: acacia_window::WindowId,
    modifiers: UiActionModifiers,
    value: f32,
) {
    push_ui_event(
        state,
        stream,
        canvas,
        source,
        window,
        UiEventKey::change(UiPropertyId::VALUE),
        modifiers,
        UiActionPayloadData::Value(UiValue::new(UiValueData::Number(f64::from(value)))),
    );
}

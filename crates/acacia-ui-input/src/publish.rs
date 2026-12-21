//! What routing publishes, and the one act a published invocation performs.
//!
//! Every reading of input in this module ends the same way: an action is put
//! on the stream with the facts of the pointer that caused it, and a native
//! control is left in the state the action says it now has. Those endings are
//! shared -- a click, a tap, a drag and a platform client's invoke request all
//! reach them -- so they live apart from the frame-by-frame reading that
//! decides which of them a frame means.

use acacia_ui_api::{
    UIActionCommand, UIActionId, UIActionModifiers, UIActionPayloadData, UIOptionValue, UIPointerButton,
    UIPointerFacts, UIValue, UIValueData,
};
use acacia_ui_mount::mounted::interaction::{DefaultAction, PointerActivation};
use acacia_ui_mount::popup::authored;

use super::*;

/// The custom `--<name>` command declared on `node` (authored or written at
/// runtime), if any. Its id is that of the whole command, `--` included, as
/// a `CommandEvent`'s `command` is (HTML §4.10.6), so a custom command never
/// shares an id with a built-in one of the same name.
pub(super) fn command_action_at(view: UITreeView<'_, '_>, node: Entity) -> Option<UIActionId> {
    let command = view.value(node, "command")?.trim();
    command
        .strip_prefix("--")
        .is_some_and(|name| !name.is_empty())
        .then(|| UIActionId::from_name(command))
}

/// The pointer facts one action reports: the identity, kind and pressure the
/// window reported for this pointer, in logical window units.
pub(super) fn pointer_facts(pointer: &UIInputPointerFrame, button: UIPointerButton, delta: [f32; 2]) -> UIPointerFacts {
    pointer.facts(button, delta)
}

/// The element this step's keys activate, and the modifiers they carry.
///
/// HTML activates a link on Enter alone, a button on Enter as it goes down
/// and on Space as it comes back up, and the other controls as either goes
/// down. Space going down on a button is remembered so its release, on that
/// button, is the activation.
pub(super) fn keyboard_target(
    world: &World,
    state: &mut MountedUIInstance,
    keyboard: &UIInputKeyStep,
) -> Option<(Entity, UIActionModifiers)> {
    let space_released = keyboard
        .key_event
        .as_ref()
        .is_some_and(|key| key.key == "Space" && key.phase == UIEventPhase::End);
    if space_released
        && let Some(armed) = state.space_activation.take()
        && state.focused_node == Some(armed)
        && activatable_by_keys(world, state, armed)
    {
        return Some((armed, keyboard.modifiers));
    }
    let row = state
        .focused_node
        .and_then(|node| state.collection_focus_at(world, node))
        .is_some_and(|focus| focus.local == 0);
    if !keyboard.submit_activate
        || !(keyboard.modifiers == UIActionModifiers::EMPTY || row)
        || keyboard.modifiers.contains(UIActionModifiers::ALT)
    {
        return None;
    }
    let target = state.focused_node?;
    if !activatable_by_keys(world, state, target) {
        return None;
    }
    let (is_plain_link, is_button) = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let kind = control_kind(view, target);
        (
            controls::is_link(view, target) && kind.is_none(),
            kind == Some(ControlKind::Button),
        )
    };
    if is_plain_link {
        return keyboard.submit.then_some((target, keyboard.modifiers));
    }
    if !keyboard.submit && is_button {
        state.space_activation = Some(target);
        return None;
    }
    Some((target, keyboard.modifiers))
}

/// Whether the keys may activate `target`: a control that answers to them, a
/// link, a collection row or column, or an element carrying a command, while
/// it is enabled and shown.
fn activatable_by_keys(world: &World, state: &MountedUIInstance, target: Entity) -> bool {
    let views = UIWorldViews::new(world);
    let view = views.tree(state);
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
    (state.collection_focus_at(world, target).is_some() || state.table_column(world, target).is_some() || activatable)
        && !is_within_disabled_control(view, target)
        && view.is_displayed(target)
}

/// What a submit or reset button with a form owner does to that form (HTML
/// §4.10.6): a submit button reports `submit` at the form, naming the
/// button's own command when it has one, and a reset button reports `reset`
/// there and, unless a listener cancels it, puts the form's controls back as
/// they were written. Answers whether `button` was one.
fn submit_or_reset_form(
    world: &mut World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    window: acacia_window::WindowId,
    modifiers: UIActionModifiers,
    button: Entity,
) -> bool {
    enum FormAction {
        Reset(Entity),
        Submit(Entity, UIActionId),
        None,
    }
    let action = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        match controls::form::owner(view, button) {
            None => FormAction::None,
            Some(form) if controls::form::is_reset_button(view, button) => FormAction::Reset(form),
            Some(form) if controls::form::is_submit_button(view, button) => {
                FormAction::Submit(form, command_action_at(view, button).unwrap_or(UIActionId::NONE))
            }
            Some(_) => FormAction::None,
        }
    };
    match action {
        FormAction::Reset(form) => {
            push_form_reset(world, state, stream.as_deref_mut(), canvas, window, modifiers, form);
            match stream.as_deref().and_then(UIActionSink::pending_default) {
                Some(event) => {
                    let form = state.identify(form);
                    default_action::hold(state, event, modifiers, DefaultAction::ResetForm { form });
                }
                None => {
                    controls::form::reset(world, state, form);
                }
            }
            true
        }
        FormAction::Submit(form, action) => {
            push_form_submit(world, state, stream, canvas, window, modifiers, form, action);
            true
        }
        FormAction::None => false,
    }
}

/// Report `submit` at `form`, carrying `action`: the command of the button
/// that submitted it, or none when the form submitted itself.
#[allow(clippy::too_many_arguments)]
pub(super) fn push_form_submit(
    world: &World,
    state: &MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    window: acacia_window::WindowId,
    modifiers: UIActionModifiers,
    form: Entity,
    action: UIActionId,
) {
    push_ui_event(
        world,
        state,
        stream,
        canvas,
        UIActionSource::new(world, state, form),
        window,
        UIEventId::Submit.at(UIEventPhase::End),
        modifiers,
        UIActionPayloadData::Command(UIActionCommand {
            action,
            argument: UIOptionValue::none(),
        }),
    );
}

/// Report `reset` at `form` as it is reset (HTML §4.10.21.4).
fn push_form_reset(
    world: &World,
    state: &MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    window: acacia_window::WindowId,
    modifiers: UIActionModifiers,
    form: Entity,
) {
    push_ui_event(
        world,
        state,
        stream,
        canvas,
        UIActionSource::new(world, state, form),
        window,
        UIEventId::Reset.at(UIEventPhase::End),
        modifiers,
        UIActionPayloadData::None,
    );
}

/// Report `click` at `target` for an activation by keys or assistive
/// technology. HTML fires it as a synthetic click: no pointer and no button,
/// at no position, with a `detail` (click count) of 0.
fn push_synthetic_click(
    world: &World,
    state: &MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    window: acacia_window::WindowId,
    modifiers: UIActionModifiers,
    target: Entity,
) {
    let facts = UIPointerFacts {
        pointer: acacia_ui_api::UIPointerId::NONE,
        pointer_type: acacia_ui_api::UIPointerType::Mouse,
        button: UIPointerButton::None,
        buttons: acacia_ui_api::UIPointerButtons::EMPTY,
        window_x: 0.0,
        window_y: 0.0,
        delta_x: 0.0,
        delta_y: 0.0,
        pressure: acacia_ui_api::UIUnitScalar::ZERO,
        click_count: 0,
    };
    acacia_ui_mount::systems::push_node_event(
        world,
        stream,
        state,
        canvas,
        target,
        window,
        UIEventId::Click.at(UIEventPhase::End),
        modifiers,
        UIActionPayloadData::Pointer(facts),
    );
}

/// Activate `target` as keys and assistive technology do: report a synthetic
/// `click` at it when HTML fires one, then run its activation behaviour, or
/// hold it while a listener of that `click` may cancel it.
#[allow(clippy::too_many_arguments)]
pub(super) fn activate_without_pointer(
    world: &mut World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    window: acacia_window::WindowId,
    modifiers: UIActionModifiers,
    target: Entity,
    click: bool,
    select_host: Option<&mut super::select::SelectMenuHost<'_>>,
) {
    if click {
        push_synthetic_click(world, state, stream.as_deref_mut(), canvas, window, modifiers, target);
        if let Some(event) = stream.as_deref().and_then(UIActionSink::pending_default) {
            default_action::hold_activation(world, state, event, modifiers, target, None);
            return;
        }
    }
    invoke(world, state, stream, canvas, window, modifiers, target, select_host);
}

/// Whether HTML activates `target` by firing `click` at it: a button, a
/// checkbox, a radio, a summary or a link. Rows, columns and elements that
/// only carry a command are Acacia's own and activate without one.
pub(super) fn clicks_when_activated(view: UITreeView<'_, '_>, target: Entity) -> bool {
    match control_kind(view, target) {
        Some(ControlKind::Button | ControlKind::Toggle | ControlKind::Radio | ControlKind::Disclosure) => true,
        Some(_) => false,
        None => controls::is_link(view, target),
    }
}

#[allow(clippy::too_many_arguments)]
fn invoke_text_input(
    world: &mut World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    window: acacia_window::WindowId,
    modifiers: UIActionModifiers,
    target: Entity,
    modality: focus::UIFocusModality,
) {
    let can_focus = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        focus::is_focusable(view, target) && focus::may_take(view, Some(target))
    };
    if can_focus && let Some(previous) = focus::seat_focus(world, state, Some(target), modality) {
        focus::flush_field_commit(world, state, stream.as_deref_mut(), canvas, window, modifiers);
        focus::push_focus_change(
            world,
            state,
            stream,
            canvas,
            window,
            modifiers,
            previous.map(|node| UIActionSource::new(world, state, node)),
            Some(UIActionSource::new(world, state, target)),
        );
    }
    if modality == focus::UIFocusModality::Keyboard && state.focused_node == Some(target) {
        controls::field_edit::apply_op(world, state, target, acacia_text::TextFieldOp::SelectAll);
    }
}

/// Whether a pointer click at `target` goes on to activate it, rather than
/// stopping at a split's divider or a tree row's disclosure.
pub(super) fn pointer_reaches_activation(
    world: &World,
    state: &MountedUIInstance,
    target: Entity,
    pointer: PointerActivation,
) -> bool {
    let is_split = {
        let views = UIWorldViews::new(world);
        controls::split::is_split(views.tree(state), target)
    };
    !is_split
        && !pointer.pressed_disclosure
        && pointer
            .position
            .and_then(|point| super::tree::disclosure(world, state, target, point))
            .is_none()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn invoke_pointer(
    world: &mut World,
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    window: acacia_window::WindowId,
    modifiers: UIActionModifiers,
    target: Entity,
    pointer: PointerActivation,
    select_host: Option<&mut super::select::SelectMenuHost<'_>>,
    pre_activated: bool,
) -> bool {
    let PointerActivation {
        position,
        pressed_disclosure,
    } = pointer;
    let is_split = {
        let views = UIWorldViews::new(world);
        controls::split::is_split(views.tree(state), target)
    };
    if is_split {
        return false;
    }
    let disclosure = position.and_then(|point| super::tree::disclosure(world, state, target, point));
    if disclosure.is_some() != pressed_disclosure {
        return false;
    }
    if let Some(root) = disclosure {
        if let Some(expanded) = super::tree::invoke(world, state, root) {
            tree_expansion(world, state, stream, canvas, window, modifiers, root, expanded);
        }
        return false;
    }
    let (target, is_text_input) = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let target = controls::label::activatable_target(view, target).unwrap_or(target);
        (target, control_kind(view, target) == Some(ControlKind::TextInput))
    };
    if is_text_input {
        invoke_text_input(
            world,
            state,
            stream,
            canvas,
            window,
            modifiers,
            target,
            focus::UIFocusModality::Pointer,
        );
        return true;
    }
    activate(
        world,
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
#[allow(clippy::too_many_arguments)]
pub(super) fn invoke(
    world: &mut World,
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    window: acacia_window::WindowId,
    modifiers: UIActionModifiers,
    target: Entity,
    select_host: Option<&mut super::select::SelectMenuHost<'_>>,
) {
    activate(
        world,
        state,
        stream,
        canvas,
        window,
        modifiers,
        target,
        select_host,
        false,
    );
}

/// [`invoke`], for a click whose checkbox or radio was `pre_activated`: its
/// checkedness already changed as the click was dispatched, so activating it
/// reports that change instead of making it.
#[allow(clippy::too_many_arguments)]
pub(super) fn activate(
    world: &mut World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    window: acacia_window::WindowId,
    modifiers: UIActionModifiers,
    target: Entity,
    select_host: Option<&mut super::select::SelectMenuHost<'_>>,
    pre_activated: bool,
) {
    let (activatable, disabled, owner_is_text_input, custom_command) = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let activatable = controls::nearest_activatable_ancestor(view, target);
        let disabled = activatable.is_some_and(|owner| is_within_disabled_control(view, owner));
        let owner_is_text_input =
            activatable.is_some_and(|owner| control_kind(view, owner) == Some(ControlKind::TextInput));
        let custom_command = activatable.and_then(|owner| {
            let action = command_action_at(view, owner)?;
            let command_target = if view
                .value(owner, authored::COMMAND_FOR)
                .is_some_and(|v| !v.trim().is_empty())
            {
                authored::invoker_target(world, state, owner, authored::COMMAND_FOR)
            } else {
                Some(owner)
            };
            command_target.map(|command_target| (command_target, action))
        });
        (activatable, disabled, owner_is_text_input, custom_command)
    };
    if disabled {
        return;
    }
    if super::picker::invoke(world, state, stream.as_deref_mut(), canvas, modifiers, target) {
        return;
    }
    if let Some(owner) = activatable
        && owner_is_text_input
    {
        invoke_text_input(
            world,
            state,
            stream,
            canvas,
            window,
            modifiers,
            owner,
            focus::UIFocusModality::Keyboard,
        );
        return;
    }
    // The nearest activatable ancestor's `command="--<name>"` is the semantic
    // command an invocation stands for. When `commandfor` is also present it
    // targets that element; otherwise the invoker itself owns the action.
    if let Some((command_target, action)) = custom_command {
        push_ui_event(
            world,
            state,
            stream.as_deref_mut(),
            canvas,
            UIActionSource::new(world, state, command_target),
            window,
            UIEventId::Command.at(UIEventPhase::End),
            modifiers,
            UIActionPayloadData::Command(UIActionCommand {
                action,
                argument: UIOptionValue::none(),
            }),
        );
    }
    if super::popup::invoke_command(world, state, stream.as_deref_mut(), canvas, modifiers, target) {
        return;
    }
    if let Some(button) = activatable
        && submit_or_reset_form(world, state, stream.as_deref_mut(), canvas, window, modifiers, button)
    {
        return;
    }
    // A popup submitted or cancelled by what was invoked inside it says so and
    // then goes, which is the whole of what invoking a dialog's buttons does.
    if super::popup::submit_or_cancel(world, state, stream.as_deref_mut(), canvas, modifiers, target) {
        return;
    }
    if let Some((header, ascending)) = state.sort_table_column(world, target) {
        push_ui_event(
            world,
            state,
            stream,
            canvas,
            UIActionSource::new(world, state, header),
            window,
            UIEventKey::change(UIPropertyId::VALUE),
            modifiers,
            UIActionPayloadData::Value(UIValue::boolean(ascending)),
        );
        return;
    }
    super::collection::select(world, state, stream.as_deref_mut(), canvas, modifiers, target, false);
    // Native toggle: invoking a two-state control flips it.
    let Some(control) = ({
        let views = UIWorldViews::new(world);
        nearest_interactive_control(views.tree(state), target)
    }) else {
        return;
    };
    if activatable.is_some_and(|owner| owner != control) {
        return;
    }
    if super::select::invoke(
        world,
        state,
        stream.as_deref_mut(),
        canvas,
        modifiers,
        control,
        select_host,
    ) {
        return;
    }
    let kind = {
        let views = UIWorldViews::new(world);
        control_kind(views.tree(state), control)
    };
    match kind {
        // Native toggle: invoking a two-state control flips it.
        Some(ControlKind::Toggle) => {
            let checked = if pre_activated {
                state.is_checked(world, control)
            } else {
                controls::toggle_checked(world, state, control)
            };
            let source = UIActionSource::new(world, state, control);
            push_ui_event(
                world,
                state,
                stream.as_deref_mut(),
                canvas,
                source.clone(),
                window,
                UIEventKey::input(UIPropertyId::VALUE),
                modifiers,
                UIActionPayloadData::Value(UIValue::boolean(checked)),
            );
            push_ui_event(
                world,
                state,
                stream,
                canvas,
                source,
                window,
                UIEventKey::change(UIPropertyId::VALUE),
                modifiers,
                UIActionPayloadData::Value(UIValue::boolean(checked)),
            );
        }
        // Native radio: invoking one takes the group from whichever member had
        // it. What changed is the group's one value, so that is what is
        // published -- once, however many members the reduction turned off.
        Some(ControlKind::Radio) if pre_activated => {
            let value = state
                .value_at(world, control, "value")
                .unwrap_or_else(|| "on".to_owned());
            report_radio(world, state, stream, canvas, window, modifiers, control, &value);
        }
        Some(ControlKind::Radio) => select_radio(world, state, stream, canvas, window, modifiers, control),
        Some(ControlKind::Tab | ControlKind::Disclosure | ControlKind::SplitView) => {
            if let Some((owner, value)) = controls::panels::invoke(world, state, control) {
                if let Some(stream) = stream.as_deref_mut() {
                    let value = if let Some(value) = value.as_bool() {
                        Some(UIValue::boolean(value))
                    } else if let Some(value) = value.as_number() {
                        Some(UIValue::new(UIValueData::Number(value)))
                    } else if let Some(value) = value.as_text() {
                        stream.push_text(value).map(UIValue::text)
                    } else {
                        None
                    };
                    if let Some(value) = value {
                        push_ui_event(
                            world,
                            state,
                            Some(stream),
                            canvas,
                            UIActionSource::new(world, state, owner),
                            window,
                            UIEventKey::change(UIPropertyId::VALUE),
                            modifiers,
                            UIActionPayloadData::Value(value),
                        );
                    }
                }
                controls::panels::flush_toggle_events(world, state, stream, canvas, modifiers);
            }
        }
        _ => {}
    }
}

/// Publish the expansion changed by the shared tree input reducer.
#[allow(clippy::too_many_arguments)]
pub(super) fn tree_expansion(
    world: &World,
    state: &MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    window: WindowId,
    modifiers: UIActionModifiers,
    root: Entity,
    expanded: bool,
) {
    push_ui_event(
        world,
        state,
        stream,
        canvas,
        UIActionSource::new(world, state, root),
        window,
        UIEventKey::change(UIPropertyId::VALUE),
        modifiers,
        UIActionPayloadData::Value(UIValue::boolean(expanded)),
    );
}

/// Reduce a radio's group and publish the value it now holds.
///
/// The value text is copied into the producing frame's arena; a frame whose
/// arena is full publishes no action rather than one naming bytes it does not
/// hold, which is the rule every payload with text follows.
fn select_radio(
    world: &mut World,
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    window: acacia_window::WindowId,
    modifiers: UIActionModifiers,
    control: Entity,
) {
    let Some((group, value)) = controls::select_radio(world, state, control) else {
        return;
    };
    report_radio(world, state, stream, canvas, window, modifiers, group, &value);
}

/// Publish the value a radio group took when `group` was checked: `input`,
/// then `change`, once however many members went off.
#[allow(clippy::too_many_arguments)]
fn report_radio(
    world: &World,
    state: &MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    window: acacia_window::WindowId,
    modifiers: UIActionModifiers,
    group: Entity,
    value: &str,
) {
    let Some(stream) = stream else {
        return;
    };
    let Some(text) = stream.push_text(value) else {
        return;
    };
    let source = UIActionSource::new(world, state, group);
    push_ui_event(
        world,
        state,
        Some(stream),
        canvas,
        source.clone(),
        window,
        UIEventKey::input(UIPropertyId::VALUE),
        modifiers,
        UIActionPayloadData::Value(UIValue::text(text)),
    );
    push_ui_event(
        world,
        state,
        Some(stream),
        canvas,
        source,
        window,
        UIEventKey::change(UIPropertyId::VALUE),
        modifiers,
        UIActionPayloadData::Value(UIValue::text(text)),
    );
}

/// Publish a control's live numeric edit (`input`).
#[allow(clippy::too_many_arguments)]
pub(super) fn push_number_input(
    world: &World,
    state: &MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    source: UIActionSource,
    window: acacia_window::WindowId,
    modifiers: UIActionModifiers,
    value: f32,
) {
    push_ui_event(
        world,
        state,
        stream,
        canvas,
        source,
        window,
        UIEventKey::input(UIPropertyId::VALUE),
        modifiers,
        UIActionPayloadData::Value(UIValue::new(UIValueData::Number(f64::from(value)))),
    );
}

/// Publish a control's committed numeric value (`change`).
#[allow(clippy::too_many_arguments)]
pub(super) fn push_number_changed(
    world: &World,
    state: &MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    source: UIActionSource,
    window: acacia_window::WindowId,
    modifiers: UIActionModifiers,
    value: f32,
) {
    push_ui_event(
        world,
        state,
        stream,
        canvas,
        source,
        window,
        UIEventKey::change(UIPropertyId::VALUE),
        modifiers,
        UIActionPayloadData::Value(UIValue::new(UIValueData::Number(f64::from(value)))),
    );
}

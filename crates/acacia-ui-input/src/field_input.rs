use std::borrow::Cow;

use super::default_action::{self, KeysHeard};
use super::publish::push_number_input;
use super::*;
use acacia_ui_api::{UiActionCommand, UiActionPayloadData, UiOptionValue, UiValue};
use acacia_ui_mount::mounted::interaction::DefaultAction;
use controls::field_variant;

/// Whether an active IME composition on `focused` owns Escape in this step.
pub(super) fn is_composing_for_escape(state: &MountedUiInstance, focused: u32, keyboard: &UiInputKeyStep) -> bool {
    if keyboard.composition.active && !keyboard.composition.preedit.is_empty() {
        return true;
    }
    if !state.text_field(focused).is_some_and(TextFieldState::is_composing) {
        return false;
    }
    let committed_all = keyboard
        .text_events
        .iter()
        .any(|event| matches!(event, UiInputTextEvent::Committed(_)))
        && !keyboard
            .text_events
            .iter()
            .any(|event| matches!(event, UiInputTextEvent::CompositionEnded));
    !committed_all
}

#[allow(clippy::too_many_arguments)]
pub(super) fn keyboard(
    state: &mut MountedUiInstance,
    focused: u32,
    keyboard: &UiInputKeyStep,
    allow_escape_cancel: bool,
    mut stream: Option<&mut UiActionSink<'_>>,
    canvas: acacia_core::Entity,
    window: WindowId,
    mut frames: Option<&mut acacia_window::WindowInputFrames>,
    commands: Option<&mut acacia_window::WindowCommands>,
    keys_heard: &KeysHeard,
) -> bool {
    let mut escape_consumed = false;
    let modifiers = keyboard.modifiers;
    let number_before =
        field_variant::is_numeric(state.view(), focused).then(|| controls::control_value(state.view(), focused));
    let mut edits = text_edit_keys_from_port(keyboard.edit_keys);
    if !field_variant::is_multiline(state.view(), focused) {
        edits.up = false;
        edits.down = false;
    }
    let cancel_composition = keyboard.cancel && is_composing_for_escape(state, focused, keyboard);
    // The text the step's key types and the edits it makes are its
    // `keydown`'s default, so they wait while a listener of that `keydown`
    // may cancel them; what a composition commits applies now, as browsers
    // never let `keydown` cancel a composition. They are held where they
    // stand, ahead of anything the rest of the step holds.
    let typing = !keys_heard.down.is_empty() && !cancel_composition;
    let (events, mut typed) = if typing {
        split_typed(state, focused, &keyboard.text_events)
    } else {
        (Cow::Borrowed(keyboard.text_events.as_slice()), String::new())
    };
    let typed_edits = if typing {
        std::mem::take(&mut edits)
    } else {
        TextEditKeys::default()
    };
    let typing_slot = state.held_defaults.len();
    let changed = text_edit::apply_text_input_frame(
        state,
        focused,
        &events,
        &keyboard.composition,
        edits,
        cancel_composition,
    );
    if cancel_composition {
        if let Some(frames) = frames.as_deref_mut()
            && frames.get(window).is_some_and(|frame| frame.composition().is_active())
        {
            frames.ingest(&acacia_window::WindowEvent {
                id: window,
                kind: acacia_window::WindowEventKind::Text(acacia_window::WindowTextEvent::CompositionEnded),
            });
        }
        escape_consumed = true;
    }
    // After the text, which arrived before the key: what was just typed is
    // part of everything.
    if keyboard.select_all {
        field_edit::apply_op(state, focused, TextFieldOp::SelectAll);
    }
    report_text_input(
        state,
        focused,
        stream.as_deref_mut(),
        canvas,
        window,
        modifiers,
        changed,
    );
    let pasted = apply_clipboard_frame(state, focused, window, keyboard.clipboard, frames, commands);
    report_text_input(state, focused, stream.as_deref_mut(), canvas, window, modifiers, pasted);
    let stepped = keyboard
        .history
        .map(history_from_port)
        .and_then(|step| field_edit::edit(state, focused, TextFieldOp::History(step)));
    report_text_input(
        state,
        focused,
        stream.as_deref_mut(),
        canvas,
        window,
        modifiers,
        stepped,
    );
    let mut number_handled = false;
    if !cancel_composition && !state.text_field(focused).is_some_and(TextFieldState::is_composing) {
        if number_before.is_some() && (keyboard.edit_keys.up || keyboard.edit_keys.down) {
            // A spin step is an edit and a commit at once, as browsers step a
            // number field: `input` for what it moved, then `change`.
            let before = controls::control_value(state.view(), focused);
            let text_before = state.direct_text_content(focused);
            field_variant::step_number(state, focused, keyboard.edit_keys.up);
            let text_after = state.direct_text_content(focused);
            report_text_input(
                state,
                focused,
                stream.as_deref_mut(),
                canvas,
                window,
                modifiers,
                (text_after != text_before).then(|| text_after.unwrap_or_default()),
            );
            let after = controls::control_value(state.view(), focused);
            if after != before {
                push_number_input(
                    stream.as_deref_mut(),
                    canvas,
                    UiActionSource::new(state, focused),
                    window,
                    modifiers,
                    after,
                );
            }
            commit(state, focused, stream.as_deref_mut(), canvas, window, modifiers);
            number_handled = true;
        }
        if allow_escape_cancel && keyboard.cancel && field_variant::is_search(state.view(), focused) {
            let before = state.direct_text_content(focused);
            clear(state, focused, stream.as_deref_mut(), canvas, window, modifiers);
            escape_consumed = state.direct_text_content(focused) != before;
        } else if allow_escape_cancel && keyboard.cancel {
            push_ui_event(
                stream.as_deref_mut(),
                canvas,
                UiActionSource::new(state, focused),
                window,
                UiEventId::Submit.at(UiEventPhase::Cancel),
                modifiers,
                UiActionPayloadData::Command(UiActionCommand {
                    action: acacia_ui_mount::action_id_for_node(state.dom(), focused)
                        .unwrap_or(acacia_ui_api::UiActionId::ZERO),
                    argument: UiOptionValue::none(),
                }),
            );
            escape_consumed = true;
        }
        if keyboard.submit {
            let multiline = field_variant::is_multiline(state.view(), focused);
            if multiline && keyboard.submit_is_newline && !modifiers.contains(acacia_ui_api::UiActionModifiers::CONTROL)
            {
                let delivered = keyboard
                    .text_events
                    .iter()
                    .any(|event| matches!(event, UiInputTextEvent::Committed(text) if text.contains(['\r', '\n'])));
                if !delivered && typing {
                    typed.push('\n');
                } else if !delivered {
                    let changed = field_edit::edit(state, focused, TextFieldOp::Commit("\n"));
                    report_text_input(
                        state,
                        focused,
                        stream.as_deref_mut(),
                        canvas,
                        window,
                        modifiers,
                        changed,
                    );
                }
            } else {
                // Enter commits a single-line field, and Control+Enter a
                // multi-line one: `change` first, then `submit`. Submitting
                // the form is the default of the key and of that `submit`,
                // held while a listener of either may cancel it.
                field_variant::finish_number(state, focused);
                commit(state, focused, stream.as_deref_mut(), canvas, window, modifiers);
                let from = super::default_action::cursor(stream.as_deref());
                submit(state, focused, stream.as_deref_mut(), canvas, window, modifiers);
                if !field_variant::is_multiline(state.view(), focused) {
                    let key = UiEventId::Submit.at(UiEventPhase::End);
                    let mut heard = keys_heard.all.clone();
                    heard.extend(default_action::listened(state, stream.as_deref(), focused, key, from));
                    if heard.is_empty() {
                        submit_implicitly(state, focused, stream.as_deref_mut(), canvas, window, modifiers);
                    } else {
                        let field = state.identify(focused);
                        default_action::hold(state, heard, modifiers, DefaultAction::ImplicitSubmit { field });
                    }
                }
                number_handled = true;
            }
        }
    }
    if typing && (!typed.is_empty() || makes_an_edit(typed_edits)) {
        let action = DefaultAction::TypeText {
            text: typed,
            edits: typed_edits,
        };
        default_action::hold_at(state, typing_slot, keys_heard.down.clone(), modifiers, action);
    }
    if !number_handled && let Some(before) = number_before {
        let after = controls::control_value(state.view(), focused);
        if before != after {
            push_number_input(
                stream,
                canvas,
                UiActionSource::new(state, focused),
                window,
                modifiers,
                after,
            );
        }
    }
    escape_consumed
}

/// Split a step's text events into those that apply now and the text its
/// key types: what it commits outside an IME composition. What a composition
/// commits, and the composition itself, apply now.
fn split_typed<'e>(
    state: &MountedUiInstance,
    focused: u32,
    events: &'e [UiInputTextEvent],
) -> (Cow<'e, [UiInputTextEvent]>, String) {
    let mut composing = state.text_field(focused).is_some_and(TextFieldState::is_composing);
    let mut now = Vec::new();
    let mut typed = String::new();
    for event in events {
        match event {
            UiInputTextEvent::Committed(text) if !composing => {
                typed.push_str(text);
                continue;
            }
            UiInputTextEvent::CompositionStarted | UiInputTextEvent::CompositionUpdated { .. } => composing = true,
            UiInputTextEvent::CompositionEnded => composing = false,
            UiInputTextEvent::Committed(_) => {}
        }
        now.push(event.clone());
    }
    (Cow::Owned(now), typed)
}

/// Whether `keys` delete or move anything, rather than only carrying the
/// held Shift and Control that shape an edit.
fn makes_an_edit(keys: TextEditKeys) -> bool {
    keys != TextEditKeys {
        extend: keys.extend,
        word: keys.word,
        ..TextEditKeys::default()
    }
}

/// Type `text` and make `edits` in the text field that has focus: the
/// default of a key's `keydown` no listener canceled. Browsers type into the
/// element focused once the `keydown`'s listeners ran, so a field a listener
/// moved focus away from types nothing.
pub(super) fn type_into_focus(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionSink<'_>>,
    canvas: acacia_core::Entity,
    window: WindowId,
    modifiers: acacia_ui_api::UiActionModifiers,
    text: &str,
    mut edits: TextEditKeys,
) {
    let Some(field) = state.focused_node else {
        return;
    };
    if control_kind(state.view(), field) != Some(ControlKind::TextInput) || state.is_disabled(field) {
        return;
    }
    if !field_variant::is_multiline(state.view(), field) {
        edits.up = false;
        edits.down = false;
    }
    let number_before =
        field_variant::is_numeric(state.view(), field).then(|| controls::control_value(state.view(), field));
    let changed = text_edit::apply_typed(state, field, text, edits);
    report_text_input(state, field, stream.as_deref_mut(), canvas, window, modifiers, changed);
    if let Some(before) = number_before {
        let after = controls::control_value(state.view(), field);
        if before != after {
            push_number_input(
                stream,
                canvas,
                UiActionSource::new(state, field),
                window,
                modifiers,
                after,
            );
        }
    }
}

fn report_text_input(
    state: &MountedUiInstance,
    focused: u32,
    stream: Option<&mut UiActionSink<'_>>,
    canvas: acacia_core::Entity,
    window: WindowId,
    modifiers: acacia_ui_api::UiActionModifiers,
    changed: Option<String>,
) {
    if let (Some(text), Some(stream)) = (changed, stream) {
        push_text_input(
            stream,
            canvas,
            UiActionSource::new(state, focused),
            window,
            modifiers,
            &text,
        );
    }
}

fn report_text_change(
    state: &MountedUiInstance,
    focused: u32,
    stream: Option<&mut UiActionSink<'_>>,
    canvas: acacia_core::Entity,
    window: WindowId,
    modifiers: acacia_ui_api::UiActionModifiers,
    changed: Option<String>,
) {
    if let (Some(text), Some(stream)) = (changed, stream) {
        push_text_changed(
            stream,
            canvas,
            UiActionSource::new(state, focused),
            window,
            modifiers,
            &text,
        );
    }
}

/// Publish `change` for what the focused field `control` holds that differs
/// from its last commit.
fn commit(
    state: &mut MountedUiInstance,
    control: u32,
    stream: Option<&mut UiActionSink<'_>>,
    canvas: acacia_core::Entity,
    window: WindowId,
    modifiers: acacia_ui_api::UiActionModifiers,
) {
    if let Some(commit) = field_edit::commit_focused_field(state, control) {
        focus::push_field_commit(stream, canvas, window, modifiers, commit);
    }
}

fn submit(
    state: &MountedUiInstance,
    focused: u32,
    stream: Option<&mut UiActionSink<'_>>,
    canvas: acacia_core::Entity,
    window: WindowId,
    modifiers: acacia_ui_api::UiActionModifiers,
) {
    let Some(stream) = stream else {
        return;
    };
    let value = state.direct_text_content(focused).unwrap_or_default();
    let Some(text) = stream.push_text(&value) else {
        return;
    };
    push_ui_event(
        Some(stream),
        canvas,
        UiActionSource::new(state, focused),
        window,
        UiEventId::Submit.at(UiEventPhase::End),
        modifiers,
        UiActionPayloadData::Command(UiActionCommand {
            action: acacia_ui_mount::action_id_for_node(state.dom(), focused)
                .unwrap_or(acacia_ui_api::UiActionId::ZERO),
            argument: UiOptionValue::some(UiValue::text(text)),
        }),
    );
}

/// Enter in a single-line field of a form submits the form implicitly (HTML
/// §4.10.21.2): through its default button, which hears a synthetic `click`
/// as a key activation does, or straight away when the form has no submit
/// button and this is its only field.
pub(super) fn submit_implicitly(
    state: &mut MountedUiInstance,
    focused: u32,
    stream: Option<&mut UiActionSink<'_>>,
    canvas: acacia_core::Entity,
    window: WindowId,
    modifiers: acacia_ui_api::UiActionModifiers,
) {
    match controls::form::implicit_submission(state.view(), focused) {
        Some(controls::form::ImplicitSubmission::Activate(button)) => {
            super::publish::activate_without_pointer(state, stream, canvas, window, modifiers, button, true, None);
        }
        Some(controls::form::ImplicitSubmission::Submit(form)) => {
            super::publish::push_form_submit(
                state,
                stream,
                canvas,
                window,
                modifiers,
                form,
                acacia_ui_api::UiActionId::ZERO,
            );
        }
        None => {}
    }
}

fn clear(
    state: &mut MountedUiInstance,
    control: u32,
    mut stream: Option<&mut UiActionSink<'_>>,
    canvas: acacia_core::Entity,
    window: WindowId,
    modifiers: acacia_ui_api::UiActionModifiers,
) {
    if controls::text_field_policy(state, control).read_only
        || state.text_field(control).is_some_and(TextFieldState::is_composing)
    {
        return;
    }
    field_edit::apply_op(state, control, TextFieldOp::SelectAll);
    let changed = field_edit::edit(
        state,
        control,
        TextFieldOp::Keys(TextEditKeys {
            delete: true,
            ..TextEditKeys::default()
        }),
    );
    if let Some(text) = changed {
        report_text_input(
            state,
            control,
            stream.as_deref_mut(),
            canvas,
            window,
            modifiers,
            Some(text.clone()),
        );
        report_text_change(state, control, stream, canvas, window, modifiers, Some(text));
        field_edit::sync_committed_baseline(state, control);
    }
}

pub(super) fn menu_edit(
    state: &mut MountedUiInstance,
    focused: u32,
    command: acacia_ui_api::input_port::UiInputTextEditCommand,
    stream: Option<&mut UiActionSink<'_>>,
    target: (acacia_core::Entity, WindowId),
    frames: Option<&mut acacia_window::WindowInputFrames>,
    commands: Option<&mut acacia_window::WindowCommands>,
) {
    use acacia_ui_api::input_port::UiInputTextEditCommand as Command;
    let (canvas, window) = target;
    let modifiers = acacia_ui_api::UiActionModifiers::EMPTY;
    let changed = match command {
        Command::Undo => field_edit::edit(state, focused, TextFieldOp::History(HistoryStep::Back)),
        Command::Redo => field_edit::edit(state, focused, TextFieldOp::History(HistoryStep::Forward)),
        Command::Cut => apply_clipboard_frame(
            state,
            focused,
            window,
            Some(UiInputClipboardIntent::Cut),
            frames,
            commands,
        ),
        Command::Copy => apply_clipboard_frame(
            state,
            focused,
            window,
            Some(UiInputClipboardIntent::Copy),
            frames,
            commands,
        ),
        Command::Paste => apply_clipboard_frame(
            state,
            focused,
            window,
            Some(UiInputClipboardIntent::Paste),
            frames,
            commands,
        ),
        Command::SelectAll => {
            field_edit::apply_op(state, focused, TextFieldOp::SelectAll);
            None
        }
    };
    report_text_input(state, focused, stream, canvas, window, modifiers, changed);
}

pub(super) fn pointer_clear(
    state: &mut MountedUiInstance,
    target: u32,
    position: [f32; 2],
    stream: Option<&mut UiActionSink<'_>>,
    canvas: acacia_core::Entity,
    window: WindowId,
    modifiers: acacia_ui_api::UiActionModifiers,
) {
    let Some(control) = nearest_interactive_control(state.view(), target) else {
        return;
    };
    let Some(layout) = state.layout_rect(control) else {
        return;
    };
    let Some(rect) = field_variant::search_clear_rect(state.view(), control, &layout) else {
        return;
    };
    if position[0] >= rect.x
        && position[0] <= rect.x + rect.width
        && position[1] >= rect.y
        && position[1] <= rect.y + rect.height
    {
        clear(state, control, stream, canvas, window, modifiers);
    }
}

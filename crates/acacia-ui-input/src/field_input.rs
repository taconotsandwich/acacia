use super::publish::push_number_changed;
use super::*;
use acacia_ui_api::{UiActionCommand, UiActionPayloadData, UiOptionValue, UiValue};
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
    let changed = text_edit::apply_text_input_frame(
        state,
        focused,
        &keyboard.text_events,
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
    report_text(
        state,
        focused,
        stream.as_deref_mut(),
        canvas,
        window,
        modifiers,
        changed,
    );
    let pasted = apply_clipboard_frame(state, focused, window, keyboard.clipboard, frames, commands);
    report_text(state, focused, stream.as_deref_mut(), canvas, window, modifiers, pasted);
    let stepped = keyboard
        .history
        .map(history_from_port)
        .and_then(|step| field_edit::edit(state, focused, TextFieldOp::History(step)));
    report_text(
        state,
        focused,
        stream.as_deref_mut(),
        canvas,
        window,
        modifiers,
        stepped,
    );
    if !cancel_composition && !state.text_field(focused).is_some_and(TextFieldState::is_composing) {
        if number_before.is_some() && (keyboard.edit_keys.up || keyboard.edit_keys.down) {
            let before = state.direct_text_content(focused);
            field_variant::step_number(state, focused, keyboard.edit_keys.up);
            let after = state.direct_text_content(focused);
            report_text(
                state,
                focused,
                stream.as_deref_mut(),
                canvas,
                window,
                modifiers,
                (after != before).then(|| after.unwrap_or_default()),
            );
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
                if !delivered {
                    let changed = field_edit::edit(state, focused, TextFieldOp::Commit("\n"));
                    report_text(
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
                let before = state.direct_text_content(focused);
                field_variant::finish_number(state, focused);
                let after = state.direct_text_content(focused);
                report_text(
                    state,
                    focused,
                    stream.as_deref_mut(),
                    canvas,
                    window,
                    modifiers,
                    (after != before).then(|| after.unwrap_or_default()),
                );
                submit(state, focused, stream.as_deref_mut(), canvas, window, modifiers);
            }
        }
    }
    if let Some(before) = number_before {
        let after = controls::control_value(state.view(), focused);
        if before != after {
            push_number_changed(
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

fn report_text(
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

fn clear(
    state: &mut MountedUiInstance,
    control: u32,
    stream: Option<&mut UiActionSink<'_>>,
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
    report_text(state, control, stream, canvas, window, modifiers, changed);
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
    report_text(state, focused, stream, canvas, window, modifiers, changed);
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

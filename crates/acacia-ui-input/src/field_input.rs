use super::default_action;
use super::publish::push_number_input;
use super::*;
use acacia_ui_api::{UIActionCommand, UIActionPayloadData, UIOptionValue, UIValue};
use acacia_ui_mount::mounted::interaction::DefaultAction;
use controls::field_variant;

/// Whether an active IME composition on `focused` owns Escape in this step.
pub(super) fn is_composing_for_escape(
    world: &World,
    state: &MountedUIInstance,
    focused: Entity,
    keyboard: &UIInputKeyStep,
) -> bool {
    if keyboard.composition.active && !keyboard.composition.preedit.is_empty() {
        return true;
    }
    if !state
        .text_field(world, focused)
        .as_deref()
        .is_some_and(TextFieldState::is_composing)
    {
        return false;
    }
    let committed_all = keyboard
        .text_events
        .iter()
        .any(|event| matches!(event, UIInputTextEvent::Committed(_)))
        && !keyboard
            .text_events
            .iter()
            .any(|event| matches!(event, UIInputTextEvent::CompositionEnded));
    !committed_all
}

#[allow(clippy::too_many_arguments)]
pub(super) fn keyboard(
    world: &mut World,
    state: &mut MountedUIInstance,
    focused: Entity,
    keyboard: &UIInputKeyStep,
    allow_escape_cancel: bool,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    window: WindowId,
    mut frames: Option<&mut acacia_window::WindowInputFrames>,
    commands: Option<&mut acacia_window::WindowCommands>,
) -> bool {
    let mut escape_consumed = false;
    let modifiers = keyboard.modifiers;
    let (number_before, multiline) = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let number_before = field_variant::is_numeric(view, focused).then(|| controls::control_value(view, focused));
        (number_before, field_variant::is_multiline(view, focused))
    };
    let mut edits = text_edit_keys_from_port(keyboard.edit_keys);
    if !multiline {
        edits.up = false;
        edits.down = false;
    }
    let cancel_composition = keyboard.cancel && is_composing_for_escape(world, state, focused, keyboard);
    let changed = text_edit::apply_text_input_frame(
        world,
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
        field_edit::apply_op(world, state, focused, TextFieldOp::SelectAll);
    }
    report_text_input(
        world,
        state,
        focused,
        stream.as_deref_mut(),
        canvas,
        window,
        modifiers,
        changed,
    );
    let pasted = apply_clipboard_frame(world, state, focused, window, keyboard.clipboard, frames, commands);
    report_text_input(
        world,
        state,
        focused,
        stream.as_deref_mut(),
        canvas,
        window,
        modifiers,
        pasted,
    );
    let stepped = keyboard
        .history
        .map(history_from_port)
        .and_then(|step| field_edit::edit(world, state, focused, TextFieldOp::History(step)));
    report_text_input(
        world,
        state,
        focused,
        stream.as_deref_mut(),
        canvas,
        window,
        modifiers,
        stepped,
    );
    let mut number_handled = false;
    let is_composing = state
        .text_field(world, focused)
        .as_deref()
        .is_some_and(TextFieldState::is_composing);
    if !cancel_composition && !is_composing {
        if number_before.is_some() && (keyboard.edit_keys.up || keyboard.edit_keys.down) {
            // A spin step is an edit and a commit at once, as browsers step a
            // number field: `input` for what it moved, then `change`.
            let before = {
                let views = UIWorldViews::new(world);
                controls::control_value(views.tree(state), focused)
            };
            let text_before = state.direct_text_content(world, focused);
            field_variant::step_number(world, state, focused, keyboard.edit_keys.up);
            let text_after = state.direct_text_content(world, focused);
            report_text_input(
                world,
                state,
                focused,
                stream.as_deref_mut(),
                canvas,
                window,
                modifiers,
                (text_after != text_before).then(|| text_after.unwrap_or_default()),
            );
            let after = {
                let views = UIWorldViews::new(world);
                controls::control_value(views.tree(state), focused)
            };
            if after != before {
                push_number_input(
                    world,
                    state,
                    stream.as_deref_mut(),
                    canvas,
                    UIActionSource::new(world, state, focused),
                    window,
                    modifiers,
                    after,
                );
            }
            commit(world, state, focused, stream.as_deref_mut(), canvas, window, modifiers);
            number_handled = true;
        }
        let is_search = {
            let views = UIWorldViews::new(world);
            field_variant::is_search(views.tree(state), focused)
        };
        if allow_escape_cancel && keyboard.cancel && is_search {
            let before = state.direct_text_content(world, focused);
            clear(world, state, focused, stream.as_deref_mut(), canvas, window, modifiers);
            escape_consumed = state.direct_text_content(world, focused) != before;
        } else if allow_escape_cancel && keyboard.cancel {
            let action = {
                let views = UIWorldViews::new(world);
                acacia_ui_mount::action_id_for_node(views.tree(state), focused)
                    .unwrap_or(acacia_ui_api::UIActionId::NONE)
            };
            push_ui_event(
                world,
                state,
                stream.as_deref_mut(),
                canvas,
                UIActionSource::new(world, state, focused),
                window,
                UIEventId::Submit.at(UIEventPhase::Cancel),
                modifiers,
                UIActionPayloadData::Command(UIActionCommand {
                    action,
                    argument: UIOptionValue::none(),
                }),
            );
            escape_consumed = true;
        }
        if keyboard.submit {
            let multiline = {
                let views = UIWorldViews::new(world);
                field_variant::is_multiline(views.tree(state), focused)
            };
            if multiline && keyboard.submit_is_newline && !modifiers.contains(acacia_ui_api::UIActionModifiers::CONTROL)
            {
                let delivered = keyboard.text_events.iter().any(|event| match event {
                    UIInputTextEvent::Committed(text) | UIInputTextEvent::KeyText(text) => text.contains(['\r', '\n']),
                    _ => false,
                });
                if !delivered {
                    let changed = field_edit::edit(world, state, focused, TextFieldOp::Commit("\n"));
                    report_text_input(
                        world,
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
                field_variant::finish_number(world, state, focused);
                commit(world, state, focused, stream.as_deref_mut(), canvas, window, modifiers);
                submit(world, state, focused, stream.as_deref_mut(), canvas, window, modifiers);
                let still_multiline = {
                    let views = UIWorldViews::new(world);
                    field_variant::is_multiline(views.tree(state), focused)
                };
                if !still_multiline {
                    if let Some(event) = stream.as_deref().and_then(UIActionSink::pending_default) {
                        default_action::hold(
                            state,
                            event,
                            modifiers,
                            DefaultAction::ImplicitSubmit { field: focused },
                        );
                    } else {
                        submit_implicitly(world, state, focused, stream.as_deref_mut(), canvas, window, modifiers);
                    }
                }
                number_handled = true;
            }
        }
    }
    if !number_handled && let Some(before) = number_before {
        let after = {
            let views = UIWorldViews::new(world);
            controls::control_value(views.tree(state), focused)
        };
        if before != after {
            push_number_input(
                world,
                state,
                stream,
                canvas,
                UIActionSource::new(world, state, focused),
                window,
                modifiers,
                after,
            );
        }
    }
    escape_consumed
}

#[allow(clippy::too_many_arguments)]
fn report_text_input(
    world: &World,
    state: &MountedUIInstance,
    focused: Entity,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    window: WindowId,
    modifiers: acacia_ui_api::UIActionModifiers,
    changed: Option<String>,
) {
    if let (Some(text), Some(stream)) = (changed, stream) {
        push_text_input(
            world,
            state,
            stream,
            canvas,
            UIActionSource::new(world, state, focused),
            window,
            modifiers,
            &text,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn report_text_change(
    world: &World,
    state: &MountedUIInstance,
    focused: Entity,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    window: WindowId,
    modifiers: acacia_ui_api::UIActionModifiers,
    changed: Option<String>,
) {
    if let (Some(text), Some(stream)) = (changed, stream) {
        push_text_changed(
            world,
            state,
            stream,
            canvas,
            UIActionSource::new(world, state, focused),
            window,
            modifiers,
            &text,
        );
    }
}

/// Publish `change` for what the focused field `control` holds that differs
/// from its last commit.
fn commit(
    world: &World,
    state: &mut MountedUIInstance,
    control: Entity,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    window: WindowId,
    modifiers: acacia_ui_api::UIActionModifiers,
) {
    if let Some(commit) = field_edit::commit_focused_field(world, state, control) {
        focus::push_field_commit(world, state, stream, canvas, window, modifiers, commit);
    }
}

fn submit(
    world: &World,
    state: &MountedUIInstance,
    focused: Entity,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    window: WindowId,
    modifiers: acacia_ui_api::UIActionModifiers,
) {
    let Some(stream) = stream else {
        return;
    };
    let value = state.direct_text_content(world, focused).unwrap_or_default();
    let Some(text) = stream.push_text(&value) else {
        return;
    };
    let action = {
        let views = UIWorldViews::new(world);
        acacia_ui_mount::action_id_for_node(views.tree(state), focused).unwrap_or(acacia_ui_api::UIActionId::NONE)
    };
    push_ui_event(
        world,
        state,
        Some(stream),
        canvas,
        UIActionSource::new(world, state, focused),
        window,
        UIEventId::Submit.at(UIEventPhase::End),
        modifiers,
        UIActionPayloadData::Command(UIActionCommand {
            action,
            argument: UIOptionValue::some(UIValue::text(text)),
        }),
    );
}

/// Enter in a single-line field of a form submits the form implicitly (HTML
/// §4.10.21.2): through its default button, which hears a synthetic `click`
/// as a key activation does, or straight away when the form has no submit
/// button and this is its only field.
pub(super) fn submit_implicitly(
    world: &mut World,
    state: &mut MountedUIInstance,
    focused: Entity,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    window: WindowId,
    modifiers: acacia_ui_api::UIActionModifiers,
) {
    let submission = {
        let views = UIWorldViews::new(world);
        controls::form::implicit_submission(views.tree(state), focused)
    };
    match submission {
        Some(controls::form::ImplicitSubmission::Activate(button)) => {
            super::publish::activate_without_pointer(
                world, state, stream, canvas, window, modifiers, button, true, None,
            );
        }
        Some(controls::form::ImplicitSubmission::Submit(form)) => {
            super::publish::push_form_submit(
                world,
                state,
                stream,
                canvas,
                window,
                modifiers,
                form,
                acacia_ui_api::UIActionId::NONE,
            );
        }
        None => {}
    }
}

fn clear(
    world: &mut World,
    state: &mut MountedUIInstance,
    control: Entity,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    window: WindowId,
    modifiers: acacia_ui_api::UIActionModifiers,
) {
    if controls::text_field_policy(world, state, control).read_only
        || state
            .text_field(world, control)
            .as_deref()
            .is_some_and(TextFieldState::is_composing)
    {
        return;
    }
    field_edit::apply_op(world, state, control, TextFieldOp::SelectAll);
    let changed = field_edit::edit(
        world,
        state,
        control,
        TextFieldOp::Keys(TextEditKeys {
            delete: true,
            ..TextEditKeys::default()
        }),
    );
    if let Some(text) = changed {
        report_text_input(
            world,
            state,
            control,
            stream.as_deref_mut(),
            canvas,
            window,
            modifiers,
            Some(text.clone()),
        );
        report_text_change(world, state, control, stream, canvas, window, modifiers, Some(text));
        field_edit::sync_committed_baseline(world, state, control);
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn menu_edit(
    world: &mut World,
    state: &mut MountedUIInstance,
    focused: Entity,
    command: acacia_ui_mount::UITextEditCommand,
    stream: Option<&mut UIActionSink<'_>>,
    target: (Entity, WindowId),
    frames: Option<&mut acacia_window::WindowInputFrames>,
    commands: Option<&mut acacia_window::WindowCommands>,
) {
    use acacia_ui_mount::UITextEditCommand as Command;
    let (canvas, window) = target;
    let modifiers = acacia_ui_api::UIActionModifiers::EMPTY;
    let changed = match command {
        Command::Undo => field_edit::edit(world, state, focused, TextFieldOp::History(HistoryStep::Back)),
        Command::Redo => field_edit::edit(world, state, focused, TextFieldOp::History(HistoryStep::Forward)),
        Command::Cut => apply_clipboard_frame(
            world,
            state,
            focused,
            window,
            Some(UIInputClipboardIntent::Cut),
            frames,
            commands,
        ),
        Command::Copy => apply_clipboard_frame(
            world,
            state,
            focused,
            window,
            Some(UIInputClipboardIntent::Copy),
            frames,
            commands,
        ),
        Command::Paste => apply_clipboard_frame(
            world,
            state,
            focused,
            window,
            Some(UIInputClipboardIntent::Paste),
            frames,
            commands,
        ),
        Command::SelectAll => {
            field_edit::apply_op(world, state, focused, TextFieldOp::SelectAll);
            None
        }
    };
    report_text_input(world, state, focused, stream, canvas, window, modifiers, changed);
}

#[allow(clippy::too_many_arguments)]
pub(super) fn pointer_clear(
    world: &mut World,
    state: &mut MountedUIInstance,
    target: Entity,
    position: [f32; 2],
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    window: WindowId,
    modifiers: acacia_ui_api::UIActionModifiers,
) {
    let Some((control, rect)) = ({
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let Some(control) = nearest_interactive_control(view, target) else {
            return;
        };
        let Some(layout) = state.layout_rect(world, control) else {
            return;
        };
        let Some(rect) = field_variant::search_clear_rect(view, control, &layout) else {
            return;
        };
        Some((control, rect))
    }) else {
        return;
    };
    if position[0] >= rect.x
        && position[0] <= rect.x + rect.width
        && position[1] >= rect.y
        && position[1] <= rect.y + rect.height
    {
        clear(world, state, control, stream, canvas, window, modifiers);
    }
}

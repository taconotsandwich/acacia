//! Copy, cut and paste for the focused text input.
//!
//! The platform clipboard is asked, never commanded: a read is a request that
//! the window answers on some later frame, and either direction can be refused.
//! So a paste is remembered on the instance that asked for it and applied when
//! its answer arrives, while a copy or a cut is handed to the window in the
//! frame the keys fired.

use acacia_ui_controls::{apply_clipboard_action, ClipboardAction, TextFieldPolicy};
use acacia_window::{WindowCommands, WindowId, WindowInputFrames};

use crate::canvas_state::UiPendingPaste;

use super::*;

/// The clipboard exchange one frame's keys asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ClipboardIntent {
    Copy,
    Cut,
    Paste,
}

/// Run this frame's clipboard exchange for `control`, reporting its new
/// committed text when the exchange changed it.
///
/// Answers are delivered before new requests start, so a paste is never applied
/// to the field twice: the request made this frame is still outstanding when it
/// is recorded.
pub(super) fn apply_clipboard_frame(
    state: &mut MountedUiInstance,
    control: u32,
    window: WindowId,
    intent: Option<ClipboardIntent>,
    frames: Option<&mut WindowInputFrames>,
    commands: Option<&mut WindowCommands>,
) -> Option<String> {
    let (Some(frames), Some(commands)) = (frames, commands) else {
        // Half an exchange is no exchange. With no window to hand text to, a
        // cut must not take it away either, so the whole thing is refused.
        state.pending_paste = None;
        return None;
    };
    // An open composition owns the field's display and its caret, so there is
    // no committed range for the clipboard to name yet.
    if state.text_composition.is_some() {
        state.pending_paste = None;
        return None;
    }

    let policy = controls::text_field_policy(state.view(), control);
    let mut changed = answered_paste(state, control, window, frames)
        .and_then(|pasted| edit(state, control, policy, ClipboardAction::Paste(&pasted)));

    match intent {
        Some(ClipboardIntent::Copy) => {
            hand_over(
                state,
                control,
                policy,
                ClipboardAction::Copy,
                window,
                frames,
                commands,
            );
        }
        Some(ClipboardIntent::Cut) => {
            if let Some(text) = hand_over(
                state,
                control,
                policy,
                ClipboardAction::Cut,
                window,
                frames,
                commands,
            ) {
                changed = Some(text);
            }
        }
        Some(ClipboardIntent::Paste) => {
            // A field that cannot be changed has nothing to ask the platform
            // for, so it never opens a request it would have to throw away.
            if !policy.read_only {
                let request = frames.read_clipboard_text(window, commands);
                state.pending_paste = Some(UiPendingPaste { control, request });
            }
        }
        None => {}
    }
    changed
}

/// The text this frame's answer carries, if the paste `control` is waiting for
/// was answered. An answer that carries no text still ends the wait.
fn answered_paste(
    state: &mut MountedUiInstance,
    control: u32,
    window: WindowId,
    frames: &WindowInputFrames,
) -> Option<String> {
    let pending = state
        .pending_paste
        .filter(|pending| pending.control == control)?;
    let result = frames
        .get(window)?
        .clipboard_results()
        .iter()
        .find(|result| result.request == pending.request)?;
    let text = result.text().map(str::to_owned);
    state.pending_paste = None;
    text
}

/// Run a copy or a cut: give the platform whatever the field lets go of, and
/// apply the removal only when it did.
fn hand_over(
    state: &mut MountedUiInstance,
    control: u32,
    policy: TextFieldPolicy,
    action: ClipboardAction<'_>,
    window: WindowId,
    frames: &mut WindowInputFrames,
    commands: &mut WindowCommands,
) -> Option<String> {
    let value = state.direct_text_content(control).unwrap_or_default();
    let outcome = apply_clipboard_action(&value, state.selection, policy, action);
    let copied = outcome.copied?;
    frames.write_clipboard_text(window, commands, copied);
    let (text, selection) = outcome.edited?;
    // A cut removes a whole range at once, so it steps back at once too.
    text_edit::commit_text_edit(state, control, text, selection, TextEditKind::Atomic)
        .then(|| state.direct_text_content(control).unwrap_or_default())
}

/// Apply one clipboard action that only edits, reporting the field's new text.
fn edit(
    state: &mut MountedUiInstance,
    control: u32,
    policy: TextFieldPolicy,
    action: ClipboardAction<'_>,
) -> Option<String> {
    let value = state.direct_text_content(control).unwrap_or_default();
    let (text, selection) =
        apply_clipboard_action(&value, state.selection, policy, action).edited?;
    // What arrives from the clipboard arrives whole and steps back whole.
    text_edit::commit_text_edit(state, control, text, selection, TextEditKind::Atomic)
        .then(|| state.direct_text_content(control).unwrap_or_default())
}

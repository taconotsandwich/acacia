//! Copy, cut and paste for the focused text input.
//!
//! The platform clipboard is asked, never commanded: a read is a request that
//! the window answers on some later frame, and either direction can be refused.
//! So a paste is remembered on the instance that asked for it and applied when
//! its answer arrives, while a copy or a cut is handed to the window in the
//! frame the keys fired.

use acacia_ui_controls::ClipboardAction;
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
    if state
        .text_field(control)
        .is_some_and(TextFieldState::is_composing)
    {
        state.pending_paste = None;
        return None;
    }

    let mut changed = answered_paste(state, control, window, frames)
        .and_then(|pasted| exchange(state, control, ClipboardAction::Paste(&pasted)).1);

    match intent {
        Some(ClipboardIntent::Copy) => {
            hand_over(
                state,
                control,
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
            if !controls::text_field_policy(state, control).read_only {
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
///
/// The field decides both halves at once, so a cut it refused to let go of has
/// removed nothing either and the clipboard and the field never disagree about
/// what happened.
fn hand_over(
    state: &mut MountedUiInstance,
    control: u32,
    action: ClipboardAction<'_>,
    window: WindowId,
    frames: &mut WindowInputFrames,
    commands: &mut WindowCommands,
) -> Option<String> {
    let (copied, changed) = exchange(state, control, action);
    frames.write_clipboard_text(window, commands, copied?);
    changed
}

/// Ask the field for one clipboard exchange: what it hands over, and the text
/// it is left holding when the exchange changed it.
fn exchange(
    state: &mut MountedUiInstance,
    control: u32,
    action: ClipboardAction<'_>,
) -> (Option<String>, Option<String>) {
    let change = text_edit::apply_op(state, control, TextFieldOp::Clipboard(action));
    (change.copied, change.value)
}

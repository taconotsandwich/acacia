//! Text input sessions: a script's claim on text input.
//!
//! Each open session asks for text until it ends. While any is open the game
//! takes text, the window composes at the newest session's candidate area
//! for the kind of text it asks for, an Enter or Escape outside a composition
//! reads as the player submitting or cancelling unless the UI's on-screen
//! keyboard is open for the sessions and takes it, and while any that blocks
//! gameplay keys is open the keyboard drives no action. The sessions of both
//! script languages live here, so a C# session and a Rust one claim text the
//! same way; whoever holds the world claims the window from
//! [`InputState::text_input_claim`].

use std::ops::Range;

use acacia_core::Rect;
use acacia_input_core::ControlId;
use acacia_input_core::raw::{Key, TextInputPurpose};

use crate::Input;
use crate::engine::InputState;
use crate::script_session::RUST_SCRIPT_SESSION;

/// How a text session claims text input.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct TextInputOptions {
    /// Where the input method composes, in the primary window's physical
    /// pixels; `None` lets the platform place its candidates.
    pub candidate_area: Option<Rect>,
    /// Whether the keyboard drives no action while the session is open, so
    /// typing into a chat box does not also move the player.
    pub block_gameplay_keys: bool,
    /// The kind of text the session asks for. It picks the layout of the
    /// platform's soft keyboard and of the engine UI's on-screen keyboard,
    /// which shows a password's draft hidden.
    pub purpose: TextInputPurpose,
}

impl TextInputOptions {
    /// Replaces [`Self::candidate_area`].
    pub fn with_candidate_area(mut self, candidate_area: Rect) -> Self {
        self.candidate_area = Some(candidate_area);
        self
    }

    /// Replaces [`Self::block_gameplay_keys`].
    pub fn with_block_gameplay_keys(mut self, block_gameplay_keys: bool) -> Self {
        self.block_gameplay_keys = block_gameplay_keys;
        self
    }

    /// Replaces [`Self::purpose`].
    pub fn with_purpose(mut self, purpose: TextInputPurpose) -> Self {
        self.purpose = purpose;
        self
    }
}

impl Default for TextInputOptions {
    fn default() -> Self {
        Self {
            candidate_area: None,
            block_gameplay_keys: true,
            purpose: TextInputPurpose::Text,
        }
    }
}

/// Why a text session refused a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum TextInputError {
    #[error("text input candidate area must be finite")]
    NonFiniteArea,
    #[error("the text input session has ended")]
    Ended,
}

/// A script's claim on text input, from [`Input::begin_text_input`]. It holds
/// until [`Self::end`], the end of the Rust scripts' session or the end of
/// play.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TextInputSession {
    handle: u64,
}

/// One open text session.
#[derive(Debug)]
struct OpenSession {
    handle: u64,
    /// The script session that began it.
    owner: u64,
    candidate_area: Option<Rect>,
    purpose: TextInputPurpose,
    #[cfg(feature = "action-maps")]
    blocks_gameplay_keys: bool,
}

/// Every open text session, oldest first.
#[derive(Debug, Default)]
pub(crate) struct TextSessions {
    next: u64,
    open: Vec<OpenSession>,
    /// The UI's on-screen keyboard is open for the sessions, as the UI last
    /// claimed: Enter and Escape are its own.
    pub(crate) osk_open: bool,
}

fn finite(area: Option<Rect>) -> Result<Option<Rect>, TextInputError> {
    match area {
        Some(rect)
            if ![rect.x(), rect.y(), rect.width(), rect.height()]
                .iter()
                .all(|value| value.is_finite()) =>
        {
            Err(TextInputError::NonFiniteArea)
        }
        _ => Ok(area),
    }
}

impl InputState {
    /// Open a text session for `owner`, the script session that begins it,
    /// and return its handle.
    pub fn begin_text_session(&mut self, owner: u64, options: TextInputOptions) -> Result<u64, TextInputError> {
        let candidate_area = finite(options.candidate_area)?;
        self.text_sessions.next += 1;
        let handle = self.text_sessions.next;
        self.text_sessions.open.push(OpenSession {
            handle,
            owner,
            candidate_area,
            purpose: options.purpose,
            #[cfg(feature = "action-maps")]
            blocks_gameplay_keys: options.block_gameplay_keys,
        });
        self.settle_text_sessions();
        Ok(handle)
    }

    /// Move where the session `handle` composes.
    pub fn set_text_session_candidate_area(&mut self, handle: u64, area: Option<Rect>) -> Result<(), TextInputError> {
        let area = finite(area)?;
        let session = self
            .text_sessions
            .open
            .iter_mut()
            .find(|session| session.handle == handle)
            .ok_or(TextInputError::Ended)?;
        session.candidate_area = area;
        Ok(())
    }

    /// End the session `handle`; false when it was not open.
    pub fn end_text_session(&mut self, handle: u64) -> bool {
        let before = self.text_sessions.open.len();
        self.text_sessions.open.retain(|session| session.handle != handle);
        let ended = self.text_sessions.open.len() != before;
        self.settle_text_sessions();
        ended
    }

    /// End every session `owner` began.
    pub fn end_text_sessions(&mut self, owner: u64) {
        self.text_sessions.open.retain(|session| session.owner != owner);
        self.settle_text_sessions();
    }

    /// Whether the session `handle` is open.
    pub fn text_session_is_open(&self, handle: u64) -> bool {
        self.text_sessions.open.iter().any(|session| session.handle == handle)
    }

    /// The game's claim on the primary window's text input: `None` while no
    /// session is open, otherwise where the newest one composes and the kind
    /// of text it asks for.
    pub fn text_input_claim(&self) -> Option<(Option<Rect>, TextInputPurpose)> {
        self.text_sessions
            .open
            .last()
            .map(|session| (session.candidate_area, session.purpose))
    }

    /// The handle of the newest open session, or `None` while none is open.
    /// The on-screen keyboard opens once for each session that becomes the
    /// newest, so one the player closed it on does not bring it back.
    pub fn newest_text_session(&self) -> Option<u64> {
        self.text_sessions.open.last().map(|session| session.handle)
    }

    /// Take this frame's Enter as the player submitting the text and its
    /// Escape as the player cancelling it, unless the input method composed
    /// this frame and took the key to commit or drop its composition, or the
    /// UI's on-screen keyboard is open and takes it to press its focused key
    /// or to close. A phone keyboard's return key arrives as Enter.
    pub(crate) fn read_text_keys(&mut self) {
        let keyboard = &self.raw_state.keyboard;
        if keyboard.composed_this_frame() || self.text_sessions.osk_open {
            return;
        }
        let down = |key: Key| {
            self.interner
                .lookup(key.path())
                .is_some_and(|id| keyboard.is_down(ControlId(id)))
        };
        let submitted = down(Key::Enter) || down(Key::NumpadEnter);
        let cancelled = down(Key::Escape);
        let keyboard = &mut self.raw_state.keyboard;
        if submitted {
            keyboard.submit();
        }
        if cancelled {
            keyboard.cancel();
        }
    }

    #[cfg(feature = "action-maps")]
    pub(crate) fn clear_text_sessions(&mut self) {
        self.text_sessions.open.clear();
    }

    fn settle_text_sessions(&mut self) {
        #[cfg(feature = "action-maps")]
        {
            let blocks = self
                .text_sessions
                .open
                .iter()
                .any(|session| session.blocks_gameplay_keys);
            self.set_gameplay_keys_blocked(blocks);
        }
        self.set_text_input_claimed(!self.text_sessions.open.is_empty());
    }
}

impl Input {
    /// Open a text session: the game takes text until it ends. While a UI
    /// field has focus, the field's caret places the candidates. Where no
    /// physical keyboard types, an on-screen keyboard shows for the session:
    /// the platform's own on a phone or tablet, and the engine UI's while the
    /// player drives the game with a controller, which composes its draft and
    /// commits it on Done.
    pub fn begin_text_input(&mut self, options: TextInputOptions) -> Result<TextInputSession, TextInputError> {
        let handle = self.state.begin_text_session(RUST_SCRIPT_SESSION, options)?;
        Ok(TextInputSession { handle })
    }
}

impl TextInputSession {
    /// Whether the session still claims text input.
    pub fn is_active(self, input: &Input) -> bool {
        input.state.text_session_is_open(self.handle)
    }

    /// Whether the input method holds text it has not committed yet.
    pub fn is_composing(self, input: &Input) -> bool {
        !self.composition(input).is_empty()
    }

    /// The text the input method is composing (its preedit), not yet committed.
    pub fn composition(self, input: &Input) -> &str {
        if !self.is_active(input) {
            return "";
        }
        &input.state.raw_state.keyboard.composition().preedit
    }

    /// The part of [`Self::composition`] the input method selected, in byte
    /// offsets; an empty range at its end when it selected nothing.
    pub fn composition_selection(self, input: &Input) -> Range<usize> {
        if !self.is_active(input) {
            return 0..0;
        }
        let composition = input.state.raw_state.keyboard.composition();
        let end = composition.preedit.len();
        match composition.selection {
            Some((start, stop)) => {
                let start = start.min(end);
                start..stop.clamp(start, end)
            }
            None => end..end,
        }
    }

    /// The text committed this frame, in the order it arrived.
    pub fn committed_this_frame(self, input: &Input) -> &str {
        if !self.is_active(input) {
            return "";
        }
        input.state.raw_state.keyboard.text_this_frame()
    }

    /// Whether the player submitted the text this frame: pressed Enter, or a
    /// phone keyboard's return key, outside a composition, or Done on the
    /// engine UI's on-screen keyboard, whose draft is committed in the same
    /// frame. The session stays open until it is ended.
    pub fn submitted_this_frame(self, input: &Input) -> bool {
        self.is_active(input) && input.state.raw_state.keyboard.submitted_this_frame()
    }

    /// Whether the player cancelled the text this frame: pressed Escape
    /// outside a composition, or Cancel on the engine UI's on-screen
    /// keyboard, which commits nothing. The session stays open until it is
    /// ended.
    pub fn cancelled_this_frame(self, input: &Input) -> bool {
        self.is_active(input) && input.state.raw_state.keyboard.cancelled_this_frame()
    }

    /// Move where the input method composes, in the primary window's
    /// physical pixels; `None` lets the platform place its candidates.
    pub fn set_candidate_area(self, input: &mut Input, area: Option<Rect>) -> Result<(), TextInputError> {
        input.state.set_text_session_candidate_area(self.handle, area)
    }

    /// End this session's claim on text input. Ending an ended session does
    /// nothing.
    pub fn end(self, input: &mut Input) {
        input.state.end_text_session(self.handle);
    }
}

#[cfg(test)]
#[path = "tests/text_session.rs"]
mod tests;

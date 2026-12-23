//! What the game asks its window for -- its cursor, and whether it takes
//! text -- which the Game View asks of the editor's window for it while the
//! game runs.

use crate::play::{PlayCursor, PlayInput, PlayModeBackend, PlayProgress, PlaySessionState, PlayTextInput};

use super::instance::PlayInstance;

/// What the game last asked its window for.
#[derive(Debug, Default)]
pub(super) struct GameWindow {
    cursor: PlayCursor,
    text_input: PlayTextInput,
}

impl GameWindow {
    /// Take what a session on a loop of its own reported changed.
    pub(super) fn report(&mut self, progress: &PlayProgress) {
        if let Some(cursor) = progress.cursor {
            self.cursor = cursor;
        }
        if let Some(text_input) = progress.text_input {
            self.text_input = text_input;
        }
    }

    /// Read what a session the editor steps asks for now.
    pub(super) fn read(&mut self, backend: &dyn PlayModeBackend) {
        self.cursor = backend.cursor();
        self.text_input = backend.text_input();
    }
}

impl PlayInstance {
    /// The cursor the game asks its window for, while the game runs. A
    /// paused game gives the editor its cursor back until it resumes, as
    /// Unity's paused Game View does.
    pub(super) fn cursor(&self) -> Option<PlayCursor> {
        self.is_playing().then_some(self.game_window.cursor)
    }

    /// Whether the game takes text, and where it composes, while the game
    /// runs. A paused game takes no text until it resumes.
    pub(super) fn text_input(&self) -> Option<PlayTextInput> {
        self.is_playing().then_some(self.game_window.text_input)
    }

    fn is_playing(&self) -> bool {
        self.state == PlaySessionState::Playing
    }

    /// Free the game's cursor. The game's window holds the free one from
    /// now on, in the shape it had, so the editor knows it without waiting
    /// for the game to say.
    pub(super) fn free_cursor(&mut self) -> Result<(), super::SessionPlayError> {
        self.send_input(PlayInput::FreeCursor)?;
        let cursor = &mut self.game_window.cursor;
        *cursor = PlayCursor {
            icon: cursor.icon,
            ..PlayCursor::FREE
        };
        Ok(())
    }
}

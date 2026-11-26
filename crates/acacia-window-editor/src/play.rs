//! The window package's part in every play session: the cursor and the text
//! input the game asks its window for, which the Game View holds for it.

use acacia_editor_play::{PlayCursor, PlayError, PlayInput, PlayTextInput};

use acacia_editor_runtime::session::PlaySession;
use acacia_editor_runtime::session_extension::{PLAY_SESSION_EXTENSIONS, PlaySessionExtension};

use crate::{cursor, text_input};

struct Window;

#[linkme::distributed_slice(PLAY_SESSION_EXTENSIONS)]
static WINDOW: &dyn PlaySessionExtension = &Window;

impl PlaySessionExtension for Window {
    fn send_input(
        &self,
        session: &mut PlaySession,
        input: &PlayInput,
    ) -> Option<Result<(), PlayError>> {
        match input {
            PlayInput::FreeCursor => {
                cursor::free(session.world_mut());
                Some(Ok(()))
            }
            _ => None,
        }
    }

    fn cursor(&self, session: &PlaySession) -> Option<PlayCursor> {
        Some(cursor::requested(session.world()))
    }

    fn text_input(&self, session: &PlaySession) -> Option<PlayTextInput> {
        Some(text_input::requested(session.world()))
    }

    fn before_script_reload(&self, session: &mut PlaySession) {
        cursor::reset(session.world_mut());
    }
}

#[cfg(test)]
#[path = "tests/play/mod.rs"]
mod tests;

//! The text input a game asks its window for, which the Game View asks of
//! the editor's window for it.

use serde::{Deserialize, Serialize};

/// Whether a game's window takes text, and where it composes. A game takes
/// text while a text session or a focused text field holds its window's text
/// input, and only then does a built game's input method open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct PlayTextInput {
    /// Whether the game's window takes text.
    pub enabled: bool,
    /// Where the game composes, as `[x, y, width, height]` fractions of its
    /// window's size, or `None` to let the platform place its candidates.
    /// Fractions hold however the Game View scales the frame.
    pub candidate_area: Option<[f32; 4]>,
}

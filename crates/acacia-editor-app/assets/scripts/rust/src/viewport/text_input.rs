//! The game's text input in the Game View. While the Game View has the
//! keyboard in Play and the game takes text, its window composes for the
//! game, as a built game's window does, with the platform's candidates
//! where the game composes over the frame.

use acacia_core::{Rect, WindowId};
use acacia_editor::play::PlayTextInput;
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui_mount::dom::Document;
use acacia_window::{TextInputClaim, Windows};

use super::{View, Viewport};
use crate::follow_up::FollowUp;

impl Viewport {
    /// The claim the game makes on the text input of the window of the Game
    /// View that has the keyboard, or none while it takes no text there.
    ///
    /// The platform's input method starts over for each game: the window
    /// gives up its text input for a frame between the claims of two games,
    /// so what the platform composes for one is not left open in the next.
    pub fn game_text_input(
        &mut self,
        session: &SessionHandle,
        doc: &Document<'_>,
        windows: Option<&Windows>,
        follow_up: &mut FollowUp,
    ) -> Option<(WindowId, TextInputClaim)> {
        let snapshot = session.read().snapshot;
        let claim = self.text_claim(snapshot.play_text_input, doc, windows);
        let game = claim.and(snapshot.play_focus);
        let before = std::mem::replace(&mut self.composes_for, game);
        if game.is_some() && before.is_some() && before != game {
            self.composes_for = None;
            follow_up.request(doc, "another game takes the window's text input on the next frame");
            return None;
        }
        claim
    }

    fn text_claim(
        &self,
        text: Option<PlayTextInput>,
        doc: &Document<'_>,
        windows: Option<&Windows>,
    ) -> Option<(WindowId, TextInputClaim)> {
        let focus = self.focus.as_ref().filter(|focus| focus.view == View::Game)?;
        let text = text.filter(|text| text.enabled)?;
        let window = acacia_core::engine::window_id_from_raw(focus.window);
        // The frame element is laid out over the drawn frame, in the
        // window's logical pixels; the platform places candidates in its
        // physical ones.
        let frame = crate::presentation::element_rect(doc, focus.element);
        let scale = windows
            .and_then(|windows| windows.get(window))
            .map_or(1.0, |state| state.scale_factor as f32);
        let candidate_area = text
            .candidate_area
            .zip(frame)
            .map(|([x, y, width, height], frame)| Rect {
                x: (frame.x + x * frame.width) * scale,
                y: (frame.y + y * frame.height) * scale,
                width: width * frame.width * scale,
                height: height * frame.height * scale,
            });
        Some((
            window,
            TextInputClaim {
                candidate_area,
                ..Default::default()
            },
        ))
    }
}

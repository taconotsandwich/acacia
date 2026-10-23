//! The game's text input in the Game View. While the Game View has the
//! keyboard in Play and the game takes text, its window composes for the
//! game, as a built game's window does, with the platform's candidates
//! where the game composes over the frame.

use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::UiPresentationSnapshot;
use acacia_window::{TextInputClaim, WindowCandidateArea, WindowId, Windows};

use super::{View, Viewport};

impl Viewport {
    /// The claim the game makes on the text input of the window of the Game
    /// View that has the keyboard, or none while it takes no text there.
    pub fn game_text_input(
        &self,
        session: &SessionHandle,
        snapshot: Option<&UiPresentationSnapshot>,
        windows: Option<&Windows>,
    ) -> Option<(WindowId, TextInputClaim)> {
        let focus = self
            .focus
            .as_ref()
            .filter(|focus| focus.view == View::Game)?;
        let text = session
            .read()
            .snapshot
            .play_text_input
            .filter(|text| text.enabled)?;
        let window = WindowId(focus.window);
        // The frame element is laid out over the drawn frame, in the
        // window's logical pixels; the platform places candidates in its
        // physical ones.
        let frame = snapshot.and_then(|snapshot| snapshot.element(focus.element)?.rect.get());
        let scale = windows
            .and_then(|windows| windows.get(window))
            .map_or(1.0, |state| state.scale_factor as f32);
        let candidate_area =
            text.candidate_area
                .zip(frame)
                .map(|([x, y, width, height], frame)| {
                    let (frame_width, frame_height) = (frame.width.get(), frame.height.get());
                    WindowCandidateArea {
                        x: (frame.x + x * frame_width) * scale,
                        y: (frame.y + y * frame_height) * scale,
                        width: width * frame_width * scale,
                        height: height * frame_height * scale,
                    }
                });
        Some((window, TextInputClaim { candidate_area }))
    }
}

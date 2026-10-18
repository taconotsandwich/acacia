//! The game's cursor in the Game View. While the Game View has the keyboard
//! in Play, its window holds the cursor the game asks for, as Unity's Game
//! View does: Escape frees it until a click into the Game View gives it back,
//! and a Game View that loses the keyboard, or a Play that ends, frees it.

use acacia_app::CursorLockMode;
use acacia_editor::play::{PlayCursor, PlayCursorLock};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_window::{WindowCommands, WindowId};

use super::{View, Viewport};

#[derive(Clone, Default)]
pub(super) struct GameCursor {
    /// The cursor the game asked for when Escape freed it, which stays free
    /// until a click or until the game asks for another.
    escaped: Option<PlayCursor>,
    /// The window holding the game's cursor, and the cursor it holds.
    held: Option<(WindowId, PlayCursor)>,
}

impl GameCursor {
    pub(super) fn escape(&mut self) {
        if let Some((_, cursor)) = self.held {
            self.escaped = Some(cursor);
        }
    }

    pub(super) fn click(&mut self) {
        self.escaped = None;
    }

    /// Hold `request` on `window`, the window of the Game View that has the
    /// keyboard, or free the cursor where it is held when there is none.
    fn hold(
        &mut self,
        window: Option<WindowId>,
        request: Option<PlayCursor>,
        commands: &mut WindowCommands,
    ) {
        if window.is_none() || self.escaped != request {
            self.escaped = None;
        }
        let wanted = window
            .zip(request)
            .filter(|(_, cursor)| *cursor != PlayCursor::default() && self.escaped.is_none());
        if wanted == self.held {
            return;
        }
        if let Some((window, _)) = self.held.take() {
            commands.set_cursor_grab_for(window, CursorLockMode::None);
            commands.set_cursor_visible_for(window, true);
        }
        if let Some((window, cursor)) = wanted {
            commands.set_cursor_grab_for(window, lock_mode(cursor.lock));
            commands.set_cursor_visible_for(window, cursor.visible);
        }
        self.held = wanted;
    }
}

fn lock_mode(lock: PlayCursorLock) -> CursorLockMode {
    match lock {
        PlayCursorLock::None => CursorLockMode::None,
        PlayCursorLock::Locked => CursorLockMode::Locked,
        PlayCursorLock::Confined => CursorLockMode::Confined,
    }
}

impl Viewport {
    /// Bring the cursor in line with the Game View's keyboard and the game.
    pub fn hold_cursor(&mut self, session: &SessionHandle, commands: &mut WindowCommands) {
        let window = self
            .focus
            .as_ref()
            .filter(|focus| focus.view == View::Game)
            .map(|focus| WindowId(focus.window));
        let request = window.and_then(|_| session.read().snapshot.play_cursor);
        self.cursor.hold(window, request, commands);
    }
}

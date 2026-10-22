//! The game's cursor in the Game View. While the Game View has the keyboard
//! in Play, its window holds the cursor the game asks for, as Unity's Game
//! View does, and the pointer takes the game's shape over the frame.
//! Shift+Escape frees it and tells the game so, and a Game View that loses
//! the keyboard, a paused game, or a Play that ends frees it.

use acacia_app::CursorLockMode;
use acacia_editor::play::{PlayCursor, PlayCursorLock};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_window::{WindowCommands, WindowId};

use super::{View, Viewport};

#[derive(Clone, Default)]
pub(super) struct GameCursor {
    /// The window of the Game View that has the keyboard, and the cursor the
    /// game asks it for.
    shown: Option<(WindowId, PlayCursor)>,
    over_frame: bool,
}

/// The window holding a cursor the game holds from the user, and how.
fn held(
    shown: Option<(WindowId, PlayCursor)>,
    over_frame: bool,
) -> Option<(WindowId, bool, PlayCursorLock)> {
    shown
        .filter(|(_, cursor)| cursor.is_held())
        .map(|(window, cursor)| (window, cursor.visible || !over_frame, cursor.lock))
}

impl GameCursor {
    /// Show `request` on `window`, the window of the Game View that has the
    /// keyboard, or free the cursor where it is held when there is none.
    fn hold(
        &mut self,
        window: Option<WindowId>,
        request: Option<PlayCursor>,
        over_frame: bool,
        commands: &mut WindowCommands,
    ) {
        let wanted = window.zip(request);
        let (before, after) = (held(self.shown, self.over_frame), held(wanted, over_frame));
        self.shown = wanted;
        self.over_frame = over_frame;
        if before == after {
            return;
        }
        if let Some((window, _, _)) = before {
            commands.set_cursor_grab_for(window, CursorLockMode::None);
            commands.set_cursor_visible_for(window, true);
        }
        if let Some((window, visible, lock)) = after {
            commands.set_cursor_grab_for(window, lock_mode(lock));
            commands.set_cursor_visible_for(window, visible);
        }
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
        let focus = self.focus.as_ref().filter(|focus| focus.view == View::Game);
        let window = focus.map(|focus| WindowId(focus.window));
        let over_frame = focus
            .is_some_and(|focus| self.hovered == Some((View::Game, focus.window, focus.element)));
        let request = window.and_then(|_| session.read().snapshot.play_cursor);
        self.cursor.hold(window, request, over_frame, commands);
    }

    /// The cursor the game asks for while the Game View has the keyboard.
    pub fn game_cursor(&self) -> Option<PlayCursor> {
        self.cursor.shown.map(|(_, cursor)| cursor)
    }
}

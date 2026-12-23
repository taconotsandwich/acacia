//! The running games of Play, and the one the panels show: the same words and
//! the same way to another game for the Game View's tabs, the Hierarchy's
//! picker, the Inspector's header and the Play menu.

use acacia_editor::{
    presentation::play::play_session_state_label, session::PlayInstanceStatus, state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::{SESSION_THREAD_CLOSED, SessionHandle};

use crate::actions::{self, ShellActionError};

/// The way through the games in the order of their plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Next,
    Previous,
}

/// Whether Play has more than one game, so a panel names the one it shows.
pub fn several(snapshot: &EditorPanelSnapshot) -> bool {
    snapshot.play_instances.len() > 1
}

/// The game the panels show.
pub fn focused(snapshot: &EditorPanelSnapshot) -> Option<&PlayInstanceStatus> {
    snapshot.play_instances.get(snapshot.play_focus?)
}

/// Why `game` cannot be shown, or nothing for one that runs.
pub fn absence(game: &PlayInstanceStatus) -> &'static str {
    if game.is_running() {
        ""
    } else if game.is_waiting() {
        "Waiting"
    } else {
        play_session_state_label(game.state)
    }
}

/// The running game `direction` leads to from the focused one, around the end
/// of the plan, or none while no other game runs.
pub fn beside(snapshot: &EditorPanelSnapshot, direction: Direction) -> Option<&PlayInstanceStatus> {
    let games = &snapshot.play_instances;
    let focus = snapshot.play_focus?;
    (1..games.len())
        .map(|distance| match direction {
            Direction::Next => focus + distance,
            Direction::Previous => focus + games.len() - distance,
        })
        .map(|index| &games[index % games.len()])
        .find(|game| game.is_running())
}

/// Shows the running game `name` in the panels.
pub fn focus(session: &SessionHandle, name: String) -> Result<(), ShellActionError> {
    session
        .with_session(move |session| session.focus_play_game(&name))
        .ok_or_else(|| ShellActionError::refused(SESSION_THREAD_CLOSED))?
        .map_err(|error| ShellActionError::CommandRejected(error.to_string()))
        .and_then(actions::result)
}

/// Shows the running game `direction` leads to.
pub fn focus_beside(session: &SessionHandle, direction: Direction) -> Result<(), ShellActionError> {
    let snapshot = session.read();
    let game = beside(&snapshot.snapshot, direction)
        .ok_or_else(|| ShellActionError::refused("No other game of Play runs."))?;
    focus(session, game.name.clone())
}

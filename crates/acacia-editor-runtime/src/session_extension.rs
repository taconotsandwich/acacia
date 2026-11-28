//! What a package adds to every play session. A package editor crate adds its
//! extension to [`PLAY_SESSION_EXTENSIONS`], so a session reaches the
//! package's input, cursor and text state though the runtime names none of
//! them.

use acacia_app::App;
use acacia_editor_play::{PlayCursor, PlayError, PlayInput, PlayInputState, PlayTextInput};

use super::session::PlaySession;

/// One package's part in every play session. Each hook takes no part unless
/// the package says otherwise.
pub trait PlaySessionExtension: Sync {
    /// Install the package into the play app before its world loads.
    /// `scripts` says the session runs scripts that read the package's state
    /// whether or not the project's packages put it there.
    fn install(&self, _app: &mut App, _scripts: bool) {}

    /// Ready the session for its next frame, before the frame ticks.
    fn before_frame(&self, _session: &mut PlaySession) -> Result<(), PlayError> {
        Ok(())
    }

    /// Take `input` for the session's game, or `None` when the package takes
    /// no input of its kind.
    fn send_input(
        &self,
        _session: &mut PlaySession,
        _input: &PlayInput,
    ) -> Option<Result<(), PlayError>> {
        None
    }

    /// What the session's game reads of its input, or `None` when the
    /// package keeps no input.
    fn input_state(&self, _session: &PlaySession) -> Option<Result<PlayInputState, PlayError>> {
        None
    }

    /// The cursor the session's game asks its window for, or `None` when the
    /// package holds no cursor.
    fn cursor(&self, _session: &PlaySession) -> Option<PlayCursor> {
        None
    }

    /// Whether the session's game takes text and where it composes, or
    /// `None` when the package holds no text input.
    fn text_input(&self, _session: &PlaySession) -> Option<PlayTextInput> {
        None
    }

    /// Forget what the session's scripts asked of the package, before they
    /// reload and start over.
    fn before_script_reload(&self, _session: &mut PlaySession) {}

    /// Queue a project test's input for the session's game, or `None` when
    /// the package takes no input of its kind.
    #[cfg(feature = "project-tests")]
    fn queue_test_input(
        &self,
        _session: &mut PlaySession,
        _command: &acacia_test::TestCommand,
    ) -> Option<Result<(), PlayError>> {
        None
    }
}

/// Every linked package's part in a play session.
#[linkme::distributed_slice]
pub static PLAY_SESSION_EXTENSIONS: [&'static dyn PlaySessionExtension];

pub(super) fn install(app: &mut App, scripts: bool) {
    for extension in PLAY_SESSION_EXTENSIONS {
        extension.install(app, scripts);
    }
}

pub(super) fn before_frame(session: &mut PlaySession) -> Result<(), PlayError> {
    PLAY_SESSION_EXTENSIONS
        .iter()
        .try_for_each(|extension| extension.before_frame(session))
}

pub(super) fn send_input(session: &mut PlaySession, input: &PlayInput) -> Result<(), PlayError> {
    PLAY_SESSION_EXTENSIONS
        .iter()
        .find_map(|extension| extension.send_input(session, input))
        .unwrap_or_else(|| match input {
            // Labels name keys for a game that reads keys, and a session
            // without a window holds no cursor to free.
            PlayInput::KeyLabels(_) | PlayInput::FreeCursor => Ok(()),
            _ => Err(PlayError::backend(
                "this play session links no package that takes play input",
            )),
        })
}

pub(super) fn input_state(session: &PlaySession) -> Result<PlayInputState, PlayError> {
    PLAY_SESSION_EXTENSIONS
        .iter()
        .find_map(|extension| extension.input_state(session))
        .unwrap_or_else(|| {
            Err(PlayError::backend(
                "this play session links no package that keeps input state",
            ))
        })
}

pub(super) fn cursor(session: &PlaySession) -> PlayCursor {
    PLAY_SESSION_EXTENSIONS
        .iter()
        .find_map(|extension| extension.cursor(session))
        .unwrap_or_default()
}

pub(super) fn text_input(session: &PlaySession) -> PlayTextInput {
    PLAY_SESSION_EXTENSIONS
        .iter()
        .find_map(|extension| extension.text_input(session))
        .unwrap_or_default()
}

pub(super) fn before_script_reload(session: &mut PlaySession) {
    for extension in PLAY_SESSION_EXTENSIONS {
        extension.before_script_reload(session);
    }
}

#[cfg(feature = "project-tests")]
pub(super) fn queue_test_input(
    session: &mut PlaySession,
    command: &acacia_test::TestCommand,
) -> Result<(), PlayError> {
    PLAY_SESSION_EXTENSIONS
        .iter()
        .find_map(|extension| extension.queue_test_input(session, command))
        .unwrap_or_else(|| {
            Err(PlayError::backend(
                "this play session links no package that takes test input",
            ))
        })
}

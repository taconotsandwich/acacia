use acacia_editor::play::{PlayError, PlayViewport};
use acacia_editor::session::{EditorCommandResult, EditorSession, SessionPlayError};
use acacia_editor::state::EditorStateError;
use acacia_node::NodeFile;

use crate::play_builds::PendingPlayBuilds;
use crate::viewport_preview::authoring_world;

#[derive(Debug, thiserror::Error)]
pub enum ExitPlayError {
    #[error(transparent)]
    Session(#[from] SessionPlayError),

    #[error("exit-play world restore failed: {0}")]
    SerializeWorld(#[from] EditorStateError),

    #[error(transparent)]
    RestoreWorld(#[from] crate::render_coordinator::RenderCoordinatorError),
}

/// A failed play action: the backend's own error kept as the variant it was
/// raised as, beside the cleanup failure a failed enter can leave behind.
///
/// Keeping the two apart is what lets the play flow route a refusal on its kind
/// (see [`missing_build`]) rather than on its wording.
/// Rendering it produces the same message the flattened string used to.
#[derive(Debug, thiserror::Error)]
pub struct PlayActionError {
    #[source]
    error: PlayError,
    cleanup: Option<String>,
}

impl PlayActionError {
    /// The error the play backend reported, as the variant it reported.
    pub fn play_error(&self) -> &PlayError {
        &self.error
    }
}

impl From<PlayError> for PlayActionError {
    fn from(error: PlayError) -> Self {
        Self { error, cleanup: None }
    }
}

impl std::fmt::Display for PlayActionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.cleanup {
            Some(cleanup) => write!(formatter, "{}; enter-play cleanup failed: {cleanup}", self.error),
            None => write!(formatter, "{}", self.error),
        }
    }
}

/// Start `plan`, or the chosen one, and seed the renderer with the authoring
/// world as one transaction. A failed seed follows the same cleanup path as a
/// failed backend lifecycle callback.
pub fn enter_play(
    session: &mut EditorSession,
    viewport: PlayViewport,
    plan: Option<&str>,
    seed: impl FnOnce(&NodeFile) -> Result<(), crate::render_coordinator::RenderCoordinatorError>,
) -> Result<EditorCommandResult, PlayActionError> {
    if !session.play_session_state().can_enter() {
        return session.enter_play_plan(plan).map_err(PlayActionError::from);
    }
    session
        .set_play_viewport(viewport)
        .map_err(|error| PlayError::backend(error.to_string()))?;
    let result = (|| {
        let command = session.enter_play_plan(plan)?;
        let world =
            authoring_world(session).map_err(|error| PlayError::backend(format!("play serialize failed: {error}")))?;
        seed(&world).map_err(|error| PlayError::backend(error.to_string()))?;
        Ok(command)
    })();
    result.map_err(|error| PlayActionError {
        error,
        cleanup: session.exit_play_mode().err().map(|error| error.to_string()),
    })
}

/// Stop the backend and restore the authoring world in its renderer.
pub fn exit_play(
    session: &mut EditorSession,
    clear_scrub: impl FnOnce(),
    restore: impl FnOnce(&NodeFile) -> Result<(), crate::render_coordinator::RenderCoordinatorError>,
) -> Result<EditorCommandResult, ExitPlayError> {
    if !session.play_session_state().can_stop() {
        return session.exit_play_mode().map_err(ExitPlayError::from);
    }
    let command = session.exit_play_mode()?;
    clear_scrub();
    restore(&authoring_world(session)?)?;
    Ok(command)
}

/// The build a failed enter lacks: the play backend refused a native plugin
/// whose dev dylib is absent, found no program for the game, or found no
/// compiled scripts for a world that holds some. The play flow answers by
/// making that build. Any other failure lacks none.
///
/// The backend reports that refusal as its own variant, so the offer is made
/// for exactly the refusal it belongs to and no rewording can reach it. The
/// variant travels the same route in-process and from the play child, which
/// serializes it whole.
pub(crate) fn missing_build(error: &PlayError) -> Option<PendingPlayBuilds> {
    match error {
        PlayError::NativePluginNotBuilt { role, .. } | PlayError::NativeScriptsNotBuilt { role, .. } => {
            Some(PendingPlayBuilds {
                native_plugins: (*role).into(),
                ..Default::default()
            })
        }
        PlayError::ScriptsNotBuilt { role, .. } => Some(PendingPlayBuilds {
            scripts: (*role).into(),
            ..Default::default()
        }),
        _ => None,
    }
}

#[cfg(test)]
#[path = "tests/play_runtime.rs"]
mod tests;

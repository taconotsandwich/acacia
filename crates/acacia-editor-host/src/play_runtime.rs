use acacia_editor::play::{PlayError, PlayViewport};
use acacia_editor::session::{EditorCommandResult, EditorSession};
use acacia_node::NodeFile;

/// A failed play action: the backend's own error kept as the variant it was
/// raised as, beside the cleanup failure a failed enter can leave behind.
///
/// Keeping the two apart is what lets the play flow route a refusal on its kind
/// (see [`play_error_requires_native_plugin_build`]) rather than on its wording.
/// Rendering it produces the same message the flattened string used to.
#[derive(Debug)]
pub struct PlayActionError {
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

/// Start the backend and seed its renderer as one transaction. A failed seed
/// follows the same cleanup path as a failed backend lifecycle callback.
pub fn enter_play(
    session: &mut EditorSession,
    viewport: PlayViewport,
    seed: impl FnOnce(&NodeFile) -> Result<(), String>,
) -> Result<EditorCommandResult, PlayActionError> {
    if !session.play_session_state().can_enter() {
        return session.enter_play_mode().map_err(PlayActionError::from);
    }
    session
        .set_play_viewport(viewport)
        .map_err(|error| PlayError::backend(error.to_string()))?;
    let result = (|| {
        let command = session.enter_play_mode()?;
        let world = session
            .to_node_file()
            .map_err(|error| PlayError::backend(format!("play serialize failed: {error}")))?;
        seed(&world).map_err(PlayError::backend)?;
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
    restore: impl FnOnce(&NodeFile) -> Result<(), String>,
) -> Result<EditorCommandResult, String> {
    if !session.play_session_state().can_stop() {
        return session.exit_play_mode().map_err(|error| error.to_string());
    }
    let command = session.exit_play_mode().map_err(|error| error.to_string())?;
    clear_scrub();
    let world = session
        .to_node_file()
        .map_err(|error| format!("exit-play world restore failed: {error}"))?;
    restore(&world)?;
    Ok(command)
}

/// Whether a failed enter is the play backend refusing a native plugin whose dev
/// dylib is absent, which the shell answers by offering that plugin's build.
///
/// The backend reports that refusal as its own variant, so the offer is made
/// for exactly the refusal it belongs to and no rewording can reach it. The
/// variant travels the same route in-process and from the play child, which
/// serializes it whole.
pub fn play_error_requires_native_plugin_build(error: &PlayError) -> bool {
    matches!(
        error,
        PlayError::NativePluginNotBuilt { .. } | PlayError::NativeScriptsNotBuilt { .. }
    )
}

#[cfg(test)]
#[path = "tests/play_runtime.rs"]
mod tests;

//! What a package does to the Play app once the project's authored settings
//! are in and before its world loads. A package editor crate registers its
//! setup, so carrying the package is all a play child does about it.

use std::path::Path;

use acacia_app::App;
use acacia_editor_play::PlayError;
use acacia_paths::AcaciaPaths;

/// The session a setup runs for.
pub struct PlaySetup<'a> {
    /// The root of the project being played.
    pub project_root: &'a Path,
    /// The user paths the host names for its data, if it names any.
    pub user_paths: Option<&'a AcaciaPaths>,
}

/// A package's setup for a play session.
pub struct PlaySetupHook(pub for<'a> fn(&mut App, &PlaySetup<'a>) -> Result<(), PlayError>);

pub(super) fn run(app: &mut App, setup: &PlaySetup<'_>) -> Result<(), PlayError> {
    acacia_editor_protocol::editor_registry()
        .entries::<PlaySetupHook>()
        .iter()
        .try_for_each(|hook| (hook.0)(app, setup))
}

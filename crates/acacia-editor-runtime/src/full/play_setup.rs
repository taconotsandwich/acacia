//! What a package does to the Play app once the project's authored settings
//! are in and before its world loads. A package editor crate adds its setup to
//! [`PLAY_SETUP_HOOKS`], so carrying the package is all a play child does
//! about it.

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

/// Every linked package's play setup. A setup reads the project itself and
/// does nothing for a project that does not enable its package.
#[linkme::distributed_slice]
pub static PLAY_SETUP_HOOKS: [fn(&mut App, &PlaySetup<'_>) -> Result<(), PlayError>];

pub(super) fn run(app: &mut App, setup: &PlaySetup<'_>) -> Result<(), PlayError> {
    PLAY_SETUP_HOOKS
        .iter()
        .try_for_each(|hook| hook(app, setup))
}

//! Play keeps the save data the built player of the same project keeps. The
//! setup registers with the play setup slice when the persistence package is in
//! this image.

use std::path::Path;

use acacia_app::App;
use acacia_editor_play::PlayError;
use acacia_editor_runtime::play_setup::{PlaySetup, PlaySetupHook};
use acacia_project::manifest::{ManifestError, ProjectManifest, load_persistence_settings};

const PERSISTENCE: for<'a> fn(&mut App, &PlaySetup<'a>) -> Result<(), PlayError> = configure;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(PlaySetupHook(PERSISTENCE));
}

/// Install the built player's own save data, so Play and the player of the
/// same project read and write the same saves. A host that names its user
/// paths keeps them in its data directory instead.
fn configure(app: &mut App, setup: &PlaySetup<'_>) -> Result<(), PlayError> {
    let Some(persistence) = player_persistence(setup.project_root)? else {
        return Ok(());
    };
    persistence
        .configure(app, setup.user_paths.map(|paths| paths.data_dir()))
        .map_err(|error| {
            PlayError::backend(format!(
                "failed to configure play mode persistence: {error}"
            ))
        })
}

/// The save data the built player of the project at `project_root` keeps, or
/// `None` when the project does not enable persistence.
fn player_persistence(
    project_root: &Path,
) -> Result<Option<acacia_runtime::PlayerPersistence>, PlayError> {
    let manifest = match ProjectManifest::load(project_root) {
        Ok(manifest) => manifest,
        Err(ManifestError::NotFound(_)) => ProjectManifest::default(),
        Err(err) => {
            return Err(PlayError::backend(format!(
                "failed to load project manifest for play mode persistence: {err}"
            )));
        }
    };
    let packages = manifest.resolve_engine_packages().map_err(|err| {
        PlayError::backend(format!(
            "failed to resolve engine packages for play mode persistence: {err}"
        ))
    })?;
    if !packages.contains("acacia-persistence") {
        return Ok(None);
    }
    let persistence = load_persistence_settings(project_root).map_err(|err| {
        PlayError::backend(format!(
            "failed to load persistence settings for play mode: {err}"
        ))
    })?;
    let secret_key_env = persistence.secret_key_env_name().map(str::to_owned);
    Ok(Some(acacia_runtime::PlayerPersistence::new(
        manifest.project.name,
        persistence.max_save_slots,
        persistence.encryption,
        persistence.integrity,
        secret_key_env,
    )))
}

#[cfg(test)]
#[path = "tests/play/mod.rs"]
mod tests;

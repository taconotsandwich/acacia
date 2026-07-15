use std::path::Path;

use acacia_app::App;
use acacia_editor_play::PlayError;
use acacia_paths::AcaciaPaths;
#[cfg(feature = "editor-package-acacia-physics3d")]
use acacia_physics3d_rapier::Physics3DPlugin;
use acacia_project::manifest::{
    load_persistence_settings, load_rendering_2d_settings, ManifestError, ProjectManifest,
};

/// Load a project manifest for editor play, treating missing manifests as empty
/// package declarations for tests and scratch projects.
fn load_manifest(project_root: &Path, context: &str) -> Result<ProjectManifest, PlayError> {
    let manifest = match ProjectManifest::load(project_root) {
        Ok(manifest) => manifest,
        Err(ManifestError::NotFound(_)) => ProjectManifest::default(),
        Err(err) => {
            return Err(PlayError::backend(format!(
                "failed to load project manifest for {context}: {err}"
            )));
        }
    };
    Ok(manifest)
}

/// Apply runtime packages declared by the source project manifest before
/// loading the authored world. This mirrors `acacia build`'s explicit
/// `[engine.packages]` model for editor play.
pub(super) fn apply_engine_packages(_app: &mut App, project_root: &Path) -> Result<(), PlayError> {
    let manifest = load_manifest(project_root, "play mode")?;
    let packages = manifest.resolve_engine_packages().map_err(|err| {
        PlayError::backend(format!(
            "failed to resolve engine packages for play mode: {err}"
        ))
    })?;
    let _ = &packages;
    // Per-dimension registration: a project that selects only the 3D physics
    // package gets `Physics3DPlugin`, and a 2D-only selection gets only
    // `Physics2DPlugin` (added below). The plugins themselves guard against a
    // duplicate `build` when `build_physics_app` already added the base stack,
    // so a repeat add here is a no-op rather than a double physics step.
    #[cfg(feature = "editor-package-acacia-physics3d")]
    if packages.contains("acacia-physics3d") {
        _app.add_plugin(Physics3DPlugin);
    }
    #[cfg(all(
        feature = "editor-package-acacia-animation",
        not(feature = "editor-package-acacia-render3d")
    ))]
    if packages.contains("acacia-animation") {
        _app.add_plugin(acacia_animation::AnimationRuntimePlugin);
    }
    #[cfg(all(
        feature = "editor-package-acacia-animation",
        feature = "editor-package-acacia-render3d"
    ))]
    if packages.contains("acacia-animation") {
        if packages.contains("acacia-render3d") {
            _app.add_plugin(acacia_animation::AnimationPlugin);
        } else {
            _app.add_plugin(acacia_animation::AnimationRuntimePlugin);
        }
    }
    #[cfg(feature = "editor-package-acacia-audio")]
    if packages.contains("acacia-audio") {
        _app.add_plugin(acacia_audio::AudioPlugin::without_output());
    }
    #[cfg(feature = "editor-package-acacia-camera")]
    if packages.contains("acacia-camera") {
        _app.add_plugin(acacia_tween::TweenPlugin::default());
    }
    #[cfg(feature = "editor-package-acacia-ui")]
    if packages.contains("acacia-ui") {
        _app.add_plugin(acacia_ui::UiPlugin);
    }
    #[cfg(feature = "editor-package-acacia-video")]
    if packages.contains("acacia-video") {
        // Register the VideoPlayer component so scripts can resolve/drive it via
        // the FFI (Play/Pause/seek/SetClip). This backend has no render stack, so
        // `video_world_system` early-returns.
        _app.add_plugin(acacia_video::VideoPlugin);
    }
    #[cfg(feature = "editor-package-acacia-render2d")]
    if packages.contains("acacia-render2d") {
        let rendering_2d = load_rendering_2d_settings(project_root).map_err(|err| {
            PlayError::backend(format!(
                "failed to load 2D rendering settings for play mode: {err}"
            ))
        })?;
        if let Some(angle) = rendering_2d.isometric_angle {
            _app.add_resource(acacia_render2d::IsometricProjection::from_angle_degrees(
                angle,
            ));
        }
        _app.add_plugin(acacia_render2d::SpritePlugin);
    }
    #[cfg(feature = "editor-package-acacia-physics2d")]
    if packages.contains("acacia-physics2d") {
        _app.add_plugin(acacia_physics2d_rapier::Physics2DPlugin);
    }
    #[cfg(feature = "editor-package-acacia-render2d")]
    if packages.contains("acacia-render2d") {
        _app.add_plugin(acacia_tilemap::TilemapPlugin);
    }

    Ok(())
}

pub(super) fn configure_play_persistence(
    _app: &mut App,
    project_root: &Path,
    user_paths: Option<&AcaciaPaths>,
) -> Result<(), PlayError> {
    let manifest = load_manifest(project_root, "play mode persistence")?;
    let packages = manifest.resolve_engine_packages().map_err(|err| {
        PlayError::backend(format!(
            "failed to resolve engine packages for play mode persistence: {err}"
        ))
    })?;
    let _ = (&manifest, &packages, user_paths);
    #[cfg(feature = "editor-package-acacia-storage")]
    if packages.contains("acacia-storage") {
        let user_paths = match user_paths {
            Some(paths) => paths.clone(),
            None => AcaciaPaths::discover().map_err(|err| {
                PlayError::backend(format!("failed to resolve editor user paths: {err}"))
            })?,
        };
        let persistence = load_persistence_settings(project_root).map_err(|err| {
            PlayError::backend(format!(
                "failed to load persistence settings for play mode: {err}"
            ))
        })?;
        let encryption = persistence
            .encryption
            .parse::<acacia_storage::PersistenceEncryption>()
            .map_err(|err| {
                PlayError::backend(format!(
                    "invalid play mode persistence encryption config: {err}"
                ))
            })?;
        let integrity = persistence
            .integrity
            .parse::<acacia_storage::PersistenceIntegrity>()
            .map_err(|err| {
                PlayError::backend(format!(
                    "invalid play mode persistence integrity config: {err}"
                ))
            })?;
        if encryption != acacia_storage::PersistenceEncryption::None
            || integrity != acacia_storage::PersistenceIntegrity::None
        {
            return Err(PlayError::backend(
                "editor play mode persistence does not support protected save data yet; set persistence encryption and integrity to 'none' for play mode",
            ));
        }

        let root = user_paths.editor_play_user_data_dir(project_root);
        _app.world
            .insert_resource(acacia_storage::PersistenceManager::filesystem(
                root,
                persistence.max_save_slots,
            ));
    }
    Ok(())
}

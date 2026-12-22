//! Refresh editor metadata from the same published image that runs project Play.

use std::path::{Path, PathBuf};

use acacia_project::native_plugins::{
    NativePluginError, crate_names_script_api,
    play_image::{ProjectPlayImage, image_root},
};
use acacia_script_manifest::ScriptManifestJson;

use super::native_manifest::{self, NativeManifestError};
use acacia_project::manifest::{ManifestError, ProjectManifest};

/// Failure refreshing a project's native script manifests.
#[derive(Debug, thiserror::Error)]
pub enum NativeRefreshError {
    #[error("failed to load project manifest for native script metadata: {0}")]
    ProjectManifest(#[source] ManifestError),
    #[error("{source}")]
    CheckPlayImage {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to resolve native plugins for script metadata: {0}")]
    ResolvePlugins(#[source] Box<NativePluginError>),
    #[error("{source}")]
    ReadScriptManifest {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid project script metadata: {source}")]
    ParseScriptManifest {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("{0}")]
    WriteManifest(#[source] Box<NativeManifestError>),
    #[error("remove stale native {kind} manifest {}: {source}", .path.display())]
    RemoveStaleManifest {
        kind: &'static str,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

/// What a [`refresh_native_script_manifest`] call did.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NativeScriptManifestRefresh {
    /// The project declares no native plugins; stale manifests were deleted so
    /// removed plugins stop exposing ghost scripts or data schemas.
    NoPlugins,
    /// The named package has published no script manifest yet, so nothing could
    /// be read and the manifest on disk was left exactly as it was. Not a fault:
    /// a project is unbuilt until its first build.
    NotBuilt { plugin: String },
    /// Nothing is built and no plugin crate names the script API, so no plugin
    /// can have scripts to wait for; the manifest on disk was left as it was.
    NoScripts,
    /// The manifest was rewritten from this many published documents.
    Written { plugins: usize },
}

/// Rewrite `project_root`'s native manifests from its plugins' script manifests.
///
/// Never builds anything, never enters play, and never loads a plugin. Every
/// document is read before anything is written. A project that is half built or
/// carries an unreadable document keeps its previous complete manifests.
pub fn refresh_native_script_manifest(project_root: &Path) -> Result<NativeScriptManifestRefresh, NativeRefreshError> {
    let manifest = match ProjectManifest::load(project_root) {
        Ok(manifest) => manifest,
        Err(ManifestError::NotFound(_)) => ProjectManifest::default(),
        Err(source) => return Err(NativeRefreshError::ProjectManifest(source)),
    };
    let scripts_dir = acacia_paths::editor_scripts_native_dir(project_root);
    // Only crates declare scripts; a built library has none.
    let crates = manifest
        .native_plugins
        .iter()
        .filter_map(|(key, plugin)| Some((key, plugin.crate_path()?)))
        .collect::<Vec<_>>();
    if crates.is_empty() {
        remove_stale_manifest(&scripts_dir)?;
        return Ok(NativeScriptManifestRefresh::NoPlugins);
    }
    // Opening an unbuilt project reads metadata; it must not invoke Cargo or
    // rustup just to discover that there is no published image to read yet.
    // Without Cargo, a crate's own manifest is the sign of scripts; one that
    // cannot be read may still have them.
    let current = image_root(project_root).join("current.json");
    if !current
        .try_exists()
        .map_err(|source| NativeRefreshError::CheckPlayImage { path: current, source })?
    {
        let scripted = crates
            .into_iter()
            .filter(|(_, path)| crate_names_script_api(project_root, path) != Some(false))
            .map(|(key, _)| key)
            .min();
        return Ok(match scripted {
            Some(plugin) => NativeScriptManifestRefresh::NotBuilt { plugin: plugin.clone() },
            None => NativeScriptManifestRefresh::NoScripts,
        });
    }
    let plugins = acacia_project::native_plugins::resolve_native_plugins(project_root, &manifest, None, &|| false)
        .map_err(|source| NativeRefreshError::ResolvePlugins(Box::new(source)))?;
    if plugins.is_empty() {
        remove_stale_manifest(&scripts_dir)?;
        return Ok(NativeScriptManifestRefresh::NoPlugins);
    }
    let scripts = plugins.iter().filter(|plugin| plugin.links_script_api).count();
    if scripts == 0 {
        remove_stale_manifest(&scripts_dir)?;
        return Ok(NativeScriptManifestRefresh::NoPlugins);
    }
    let image = match ProjectPlayImage::load(project_root) {
        Ok(image) => image,
        Err(_) => {
            return Ok(NativeScriptManifestRefresh::NotBuilt {
                plugin: plugins
                    .iter()
                    .find(|plugin| plugin.links_script_api)
                    .unwrap()
                    .declared
                    .package_name
                    .clone(),
            });
        }
    };
    let text = std::fs::read_to_string(&image.manifest).map_err(|source| NativeRefreshError::ReadScriptManifest {
        path: image.manifest.clone(),
        source,
    })?;
    let document: ScriptManifestJson =
        serde_json::from_str(&text).map_err(|source| NativeRefreshError::ParseScriptManifest {
            path: image.manifest.clone(),
            source,
        })?;
    native_manifest::write_documents(&[document], &scripts_dir)
        .map_err(|source| NativeRefreshError::WriteManifest(Box::new(source)))?;
    Ok(NativeScriptManifestRefresh::Written { plugins: scripts })
}

fn remove_stale_manifest(scripts_dir: &Path) -> Result<(), NativeRefreshError> {
    for (file_name, kind) in [
        (acacia_api_manifest::NATIVE_BEHAVIOR_MANIFEST_FILE, "behavior"),
        (acacia_api_manifest::NATIVE_DATA_MANIFEST_FILE, "data"),
    ] {
        let path = scripts_dir.join(file_name);
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(source) => {
                return Err(NativeRefreshError::RemoveStaleManifest { kind, path, source });
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/native_refresh.rs"]
mod tests;

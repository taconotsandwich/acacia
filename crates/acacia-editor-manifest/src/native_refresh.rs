//! Refresh editor metadata from the same published image that runs project Play.

use std::path::Path;

use acacia_project::native_plugins::{
    crate_names_script_api,
    play_image::{ProjectPlayImage, image_root},
};
use acacia_script_manifest::{SCRIPT_MANIFEST_JSON_SCHEMA, ScriptManifestJson};

use super::native_manifest;
use acacia_project::manifest::{ManifestError, ProjectManifest};

const SCRIPTS_DIR: &str = "builds/editor/debug/scripts-native";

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
pub fn refresh_native_script_manifest(
    project_root: &Path,
) -> Result<NativeScriptManifestRefresh, String> {
    let manifest = match ProjectManifest::load(project_root) {
        Ok(manifest) => manifest,
        Err(ManifestError::NotFound(_)) => ProjectManifest::default(),
        Err(error) => {
            return Err(format!(
                "failed to load project manifest for native script metadata: {error}"
            ));
        }
    };
    let scripts_dir = project_root.join(SCRIPTS_DIR);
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
    if !image_root(project_root)
        .join("current.json")
        .try_exists()
        .map_err(|error| error.to_string())?
    {
        let scripted = crates
            .into_iter()
            .filter(|(_, path)| crate_names_script_api(project_root, path) != Some(false))
            .map(|(key, _)| key)
            .min();
        return Ok(match scripted {
            Some(plugin) => NativeScriptManifestRefresh::NotBuilt {
                plugin: plugin.clone(),
            },
            None => NativeScriptManifestRefresh::NoScripts,
        });
    }
    let plugins = acacia_project::native_plugins::resolve_native_plugins(
        project_root,
        &manifest,
        None,
        &|| false,
    )
    .map_err(|error| format!("failed to resolve native plugins for script metadata: {error}"))?;
    if plugins.is_empty() {
        remove_stale_manifest(&scripts_dir)?;
        return Ok(NativeScriptManifestRefresh::NoPlugins);
    }
    let scripts = plugins
        .iter()
        .filter(|plugin| plugin.links_script_api)
        .count();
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
                    .package_name
                    .clone(),
            });
        }
    };
    let text = std::fs::read_to_string(&image.manifest).map_err(|error| error.to_string())?;
    let document: ScriptManifestJson = serde_json::from_str(&text)
        .map_err(|error| format!("invalid project script metadata: {error}"))?;
    if document.schema != SCRIPT_MANIFEST_JSON_SCHEMA {
        return Err(format!(
            "project script metadata has schema {}, expected {SCRIPT_MANIFEST_JSON_SCHEMA}; rebuild native scripts",
            document.schema
        ));
    }
    native_manifest::write_documents(&[document], &scripts_dir)?;
    Ok(NativeScriptManifestRefresh::Written { plugins: scripts })
}

fn remove_stale_manifest(scripts_dir: &Path) -> Result<(), String> {
    for (file_name, kind) in [
        (native_manifest::FILE_NAME, "behavior"),
        (native_manifest::DATA_FILE_NAME, "data"),
    ] {
        let path = scripts_dir.join(file_name);
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!(
                    "remove stale native {kind} manifest {}: {error}",
                    path.display()
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/native_refresh.rs"]
mod tests;

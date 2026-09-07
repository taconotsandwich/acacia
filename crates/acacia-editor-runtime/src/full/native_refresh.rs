//! Refresh editor metadata from the same published image that runs project Play.

use std::path::Path;

use acacia_project::native_plugins::play_image::ProjectPlayImage;
use acacia_script_manifest::{ScriptManifestJson, SCRIPT_MANIFEST_JSON_SCHEMA};

use super::{native_manifest, project_config, SCRIPTS_DIR};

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
    /// The manifest was rewritten from this many published documents.
    Written { plugins: usize },
}

/// Rewrite `project_root`'s native manifests from its plugins' script manifests.
///
/// Never builds anything, never enters play, and never loads a plugin. Every
/// document is read before anything is written, so a project that is half built
/// - or carries one unreadable document - keeps the manifests it already had
/// rather than a manifest describing only the plugins that happened to work.
pub fn refresh_native_script_manifest(
    project_root: &Path,
) -> Result<NativeScriptManifestRefresh, String> {
    let plugins =
        project_config::resolve_native_plugins(project_root).map_err(|error| error.to_string())?;
    let scripts_dir = project_root.join(SCRIPTS_DIR);
    if plugins.is_empty() {
        remove_stale_manifest(&scripts_dir)?;
        return Ok(NativeScriptManifestRefresh::NoPlugins);
    }
    let scripts = plugins
        .iter()
        .filter(|plugin| plugin.carries_rust_scripts())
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
                    .find(|plugin| plugin.carries_rust_scripts())
                    .unwrap()
                    .package_name
                    .clone(),
            })
        }
    };
    let text = std::fs::read_to_string(&image.manifest).map_err(|error| error.to_string())?;
    let document: ScriptManifestJson = serde_json::from_str(&text)
        .map_err(|error| format!("invalid project script metadata: {error}"))?;
    if document.schema != SCRIPT_MANIFEST_JSON_SCHEMA {
        return Err(format!("project script metadata has schema {}, expected {SCRIPT_MANIFEST_JSON_SCHEMA}; rebuild native scripts", document.schema));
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

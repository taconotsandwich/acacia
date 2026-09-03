//! Refreshing a project's native (Rust) manifests outside play.
//!
//! The manifest is what tells the editor which Rust scripts a project has, so it
//! has to exist before the first play session - otherwise a freshly opened
//! project with built plugins shows no Rust scripts in the attach list.
//!
//! It is rebuilt from the script manifest each plugin's own image published when
//! the project was built, never from the plugin artifact: no cargo, no world, no
//! play session, and - unlike play mode, which does load the dylibs - no project
//! code running inside the editor process at all. Reading a document is what
//! makes a refresh cheap enough to be an ordinary editor operation.

use std::path::{Path, PathBuf};

use acacia_project::native_plugins::ResolvedNativePlugin;
use acacia_script_rs::{ScriptManifestJson, SCRIPT_ABI_REVISION, SCRIPT_MANIFEST_JSON_SCHEMA};

use super::{native_manifest, project_config, SCRIPTS_DIR};

/// The artifact-layout directory of the dev profile, which is the only one an
/// editor session reads: the editor builds and plays a project's plugins in dev.
const DEV_PROFILE: &str = "debug";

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
    let triple = host_target_triple()?;
    if let Some(plugin) = plugins
        .iter()
        .find(|plugin| !document_path(&plugin.crate_dir, triple).exists())
    {
        return Ok(NativeScriptManifestRefresh::NotBuilt {
            plugin: plugin.package_name.clone(),
        });
    }
    let documents = plugins
        .iter()
        .map(|plugin| read_document(plugin, triple))
        .collect::<Result<Vec<_>, String>>()?;
    native_manifest::write_documents(&documents, &scripts_dir)?;
    Ok(NativeScriptManifestRefresh::Written {
        plugins: documents.len(),
    })
}

/// Where the plugin rooted at `crate_dir` publishes its script manifest.
///
/// The one path rule, shared with the build that writes the file
/// ([`acacia_dylib::script_manifest_output_path`]), so neither side can move the
/// document without the other following.
pub(super) fn document_path(crate_dir: &Path, target_triple: &str) -> PathBuf {
    acacia_dylib::script_manifest_output_path(crate_dir, target_triple, DEV_PROFILE)
}

/// The target triple the build names a document's directory after.
///
/// A desktop build fixes one triple per host operating system rather than per
/// architecture, so this is a mapping by OS and not by
/// `std::env::consts::ARCH`; the spellings are the build's own, which is why
/// Windows is the GNU ABI. Spelled here because the editor deliberately does not
/// link the build tool.
pub(super) fn host_target_triple() -> Result<&'static str, String> {
    match std::env::consts::OS {
        "macos" => Ok("aarch64-apple-darwin"),
        "linux" => Ok("x86_64-unknown-linux-gnu"),
        "windows" => Ok("x86_64-pc-windows-gnu"),
        other => Err(format!(
            "'{other}' is not a platform the build targets, so no native plugin can have \
             published a script manifest for it"
        )),
    }
}

/// Read and validate one plugin's document.
///
/// Every failure names the package the user declared, because the path it points
/// at is inside a target directory the user never typed.
fn read_document(
    plugin: &ResolvedNativePlugin,
    target_triple: &str,
) -> Result<ScriptManifestJson, String> {
    let name = &plugin.package_name;
    let path = document_path(&plugin.crate_dir, target_triple);
    let text = std::fs::read_to_string(&path).map_err(|error| {
        format!(
            "native plugin '{name}': reading its script manifest {}: {error}",
            path.display()
        )
    })?;
    let document: ScriptManifestJson = serde_json::from_str(&text).map_err(|error| {
        format!(
            "native plugin '{name}': its script manifest {} is not a manifest document: {error}; \
             rebuild the project",
            path.display()
        )
    })?;
    if document.schema != SCRIPT_MANIFEST_JSON_SCHEMA {
        return Err(format!(
            "native plugin '{name}': its script manifest {} is schema {}, but this editor reads \
             schema {SCRIPT_MANIFEST_JSON_SCHEMA}; rebuild the project",
            path.display(),
            document.schema
        ));
    }
    if document.abi_revision != SCRIPT_ABI_REVISION {
        return Err(format!(
            "native plugin '{name}': its script manifest {} was published against script ABI \
             revision {}, but this editor speaks {SCRIPT_ABI_REVISION}; rebuild the project",
            path.display(),
            document.abi_revision
        ));
    }
    Ok(document)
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

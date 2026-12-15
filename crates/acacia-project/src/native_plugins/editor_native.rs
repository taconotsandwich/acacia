//! The native plugins a project opted in to the editor process.
//!
//! Opening a project never runs Cargo, so the editor loads what the last plugin
//! build published here.

use std::io;
use std::path::{Path, PathBuf};

use acacia_asset::{Sha256Digest, hash_file};
use serde::{Deserialize, Serialize};

use crate::{
    manifest::{ManifestError, NativePluginSource, ProjectManifest},
    native_plugin_features::NativePluginFeatures,
};

#[derive(Debug, thiserror::Error)]
pub enum EditorNativeImageError {
    #[error(transparent)]
    Manifest(#[from] ManifestError),
    #[error(transparent)]
    NativePlugin(#[from] NativePluginError),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(
        "The native plugins built for the editor are not the ones this project declares; rebuild the project's plugins"
    )]
    DeclaredPluginsMismatch,
}

use super::{
    HostPluginRole, NativePluginError, TARGET_TRIPLE,
    host_artifact::{build_host_artifact, snapshot_prebuilt_artifact},
    prebuilt_native_plugins, resolve_native_plugins_at, resolve_project_dir, rustc_host_target, validate_host_target,
};

/// One plugin's published library. Its path holds its digest, so an unchanged
/// plugin keeps the same path from build to build.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditorNativePlugin {
    pub key: String,
    pub library: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditorNativeImage {
    pub plugins: Vec<EditorNativePlugin>,
    project: PathBuf,
    declared: Vec<DeclaredPlugin>,
}

/// What an image was built from: a crate with its features, or a built library
/// with its digest, so that replacing the library asks for another image.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum DeclaredPlugin {
    Crate {
        key: String,
        path: PathBuf,
        features: NativePluginFeatures,
    },
    Library {
        key: String,
        path: PathBuf,
        sha256: Sha256Digest,
    },
}

impl DeclaredPlugin {
    fn key(&self) -> &str {
        match self {
            Self::Crate { key, .. } | Self::Library { key, .. } => key,
        }
    }
}

/// What the last plugin build published. Its timestamp is that of the build, as
/// an unchanged plugin's library keeps an older one.
pub fn pointer(project: &Path) -> PathBuf {
    acacia_paths::project_cache_dir(project)
        .join("editor-native-plugins")
        .join("current.json")
}

impl EditorNativeImage {
    /// The plugins the editor should load. `None` when the project opts none in
    /// or has not built them yet. An image built for other plugins than the
    /// manifest declares now is an error, so that a rebuild gets asked for.
    pub fn load(project: &Path) -> Result<Option<Self>, EditorNativeImageError> {
        let manifest = ProjectManifest::load(project)?;
        let pointer = pointer(project);
        if !manifest.native_plugins.values().any(|plugin| plugin.editor) || !pointer.exists() {
            return Ok(None);
        }
        let image: Self = serde_json::from_slice(&std::fs::read(pointer)?)?;
        let project = project.canonicalize()?;
        if image.project != project || image.declared != declared(&project, &manifest)? {
            return Err(EditorNativeImageError::DeclaredPluginsMismatch);
        }
        Ok(Some(image))
    }
}

/// Build every opted-in plugin, and publish them together once all of them built.
pub fn build(
    project: &Path,
    manifest: &ProjectManifest,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<Option<EditorNativeImage>, NativePluginError> {
    let project = resolve_project_dir(project)?;
    let opted_in = resolve_native_plugins_at(&project, manifest, |plugin| plugin.editor)?;
    let prebuilt = prebuilt_native_plugins(&project, manifest, TARGET_TRIPLE, |plugin| plugin.editor)?;
    if opted_in.is_empty() && prebuilt.is_empty() {
        return Ok(None);
    }
    // Read before anything is published: a library replaced during the build
    // then leaves an image that asks for the next one.
    let declared = declared(&project, manifest).map_err(|error| publish_failure(&project)(error.to_string()))?;
    let mut plugins = Vec::with_capacity(opted_in.len() + prebuilt.len());
    if !opted_in.is_empty() {
        let host_target = rustc_host_target(None, should_cancel)?;
        validate_host_target(&host_target)?;
        for plugin in opted_in {
            if !plugin.declares_cdylib() {
                return Err(NativePluginError::MissingEditorCdylib {
                    plugin: plugin.key,
                    path: plugin.crate_dir.join("Cargo.toml"),
                });
            }
            let artifact = build_host_artifact(
                &project,
                plugin,
                &host_target,
                HostPluginRole::Client,
                acacia_dylib::importer_dependencies::validate_editor_plugin_dependencies,
                None,
                should_cancel,
            )?;
            plugins.push(EditorNativePlugin {
                key: artifact.key,
                library: artifact.path,
            });
        }
    }
    for plugin in &prebuilt {
        let artifact = snapshot_prebuilt_artifact(
            &project,
            plugin,
            acacia_dylib::importer_dependencies::validate_editor_plugin_dependencies,
            None,
            should_cancel,
        )?;
        plugins.push(EditorNativePlugin {
            key: artifact.key,
            library: artifact.path,
        });
    }
    plugins.sort_by(|left, right| left.key.cmp(&right.key));
    let image = EditorNativeImage {
        plugins,
        declared,
        project: project.clone(),
    };
    publish(&project, &image).map_err(publish_failure(&project))?;
    Ok(Some(image))
}

fn publish(project: &Path, image: &EditorNativeImage) -> Result<(), String> {
    let pointer = pointer(project);
    let root = pointer.parent().expect("the pointer sits in a directory");
    std::fs::create_dir_all(root).map_err(|error| error.to_string())?;
    let next = root.join("next.json");
    std::fs::write(&next, serde_json::to_vec(image).map_err(|error| error.to_string())?)
        .map_err(|error| error.to_string())?;
    std::fs::rename(next, pointer).map_err(|error| error.to_string())
}

fn publish_failure(project: &Path) -> impl FnOnce(String) -> NativePluginError + '_ {
    move |message| NativePluginError::PublishEditorImage {
        path: pointer(project),
        message,
    }
}

fn declared(project: &Path, manifest: &ProjectManifest) -> Result<Vec<DeclaredPlugin>, EditorNativeImageError> {
    let mut declared = manifest
        .native_plugins
        .iter()
        .filter(|(_, plugin)| plugin.editor)
        .filter_map(|(key, plugin)| match &plugin.source {
            NativePluginSource::Crate { path, features } => Some((key, path, features)),
            NativePluginSource::Library(_) => None,
        })
        .map(|(key, path, features)| {
            Ok(DeclaredPlugin::Crate {
                key: key.clone(),
                path: project.join(path).canonicalize()?,
                features: features.clone(),
            })
        })
        .collect::<Result<Vec<_>, EditorNativeImageError>>()?;
    for plugin in prebuilt_native_plugins(project, manifest, TARGET_TRIPLE, |plugin| plugin.editor)? {
        declared.push(DeclaredPlugin::Library {
            sha256: hash_file(&plugin.path)?,
            key: plugin.key,
            path: plugin.path,
        });
    }
    declared.sort_by(|left, right| left.key().cmp(right.key()));
    Ok(declared)
}

#[cfg(test)]
#[path = "../tests/native_plugins/editor_native.rs"]
mod tests;

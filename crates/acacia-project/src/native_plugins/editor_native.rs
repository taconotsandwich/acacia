//! The native plugins a project opted in to the editor process.
//!
//! Opening a project never runs Cargo, so the editor loads what the last plugin
//! build published here.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{
    manifest::{NativePluginSource, ProjectManifest},
    native_plugin_features::NativePluginFeatures,
};

use super::{
    HostPluginRole, NativePluginError, host_artifact::build_host_artifact,
    resolve_native_plugins_at, resolve_project_dir, rustc_host_target, validate_host_target,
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
    declared: Vec<(String, PathBuf, NativePluginFeatures)>,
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
    pub fn load(project: &Path) -> Result<Option<Self>, String> {
        let manifest = ProjectManifest::load(project).map_err(|error| error.to_string())?;
        let pointer = pointer(project);
        if !manifest.native_plugins.values().any(|plugin| plugin.editor) || !pointer.exists() {
            return Ok(None);
        }
        let image: Self =
            serde_json::from_slice(&std::fs::read(pointer).map_err(|error| error.to_string())?)
                .map_err(|error| error.to_string())?;
        let project = project.canonicalize().map_err(|error| error.to_string())?;
        if image.project != project || image.declared != declared(&project, &manifest)? {
            return Err("The native plugins built for the editor are not the ones this project declares; rebuild the project's plugins".into());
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
    if opted_in.is_empty() {
        return Ok(None);
    }
    let host_target = rustc_host_target(None, should_cancel)?;
    validate_host_target(&host_target)?;
    let mut plugins = Vec::with_capacity(opted_in.len());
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
    let image = EditorNativeImage {
        plugins,
        declared: declared(&project, manifest).map_err(publish_failure(&project))?,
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
    std::fs::write(
        &next,
        serde_json::to_vec(image).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    std::fs::rename(next, pointer).map_err(|error| error.to_string())
}

fn publish_failure(project: &Path) -> impl FnOnce(String) -> NativePluginError + '_ {
    move |message| NativePluginError::PublishEditorImage {
        path: pointer(project),
        message,
    }
}

fn declared(
    project: &Path,
    manifest: &ProjectManifest,
) -> Result<Vec<(String, PathBuf, NativePluginFeatures)>, String> {
    let mut declared = manifest
        .native_plugins
        .iter()
        .filter(|(_, plugin)| plugin.editor)
        .filter_map(|(key, plugin)| match &plugin.source {
            NativePluginSource::Crate { path, features } => Some((key, path, features)),
            NativePluginSource::Library(_) => None,
        })
        .map(|(key, path, features)| {
            Ok((
                key.clone(),
                project
                    .join(path)
                    .canonicalize()
                    .map_err(|error| error.to_string())?,
                features.clone(),
            ))
        })
        .collect::<Result<Vec<_>, String>>()?;
    declared.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(declared)
}

#[cfg(test)]
#[path = "../tests/native_plugins/editor_native.rs"]
mod tests;

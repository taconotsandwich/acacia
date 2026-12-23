use std::path::{Path, PathBuf};
use std::time::SystemTime;

use acacia_asset::RuntimeRole;
use acacia_project::manifest::ProjectManifest;
use acacia_project::native_plugins::{
    NATIVE_SOURCE_EXTENSIONS, TARGET_TRIPLE,
    editor_native::{self, EditorNativeImage},
    play_image::{ProjectPlayImage, role_image_root},
    resolve_native_plugins_for_target,
};

/// Extensions that feed a cargo build of a plugin crate. `.rs` is the source,
/// `.toml` covers `Cargo.toml` (dependencies, `[lib]`, features) and any config
/// the crate carries, both of which invalidate the artifact just as a source edit
/// does.
const PLUGIN_SOURCE_EXTENSIONS: [&str; 2] = ["rs", "toml"];

/// Files that feed the build without an interesting extension. A lockfile change
/// means a different dependency graph was resolved.
const PLUGIN_SOURCE_FILES: [&str; 1] = ["Cargo.lock"];

/// Directory name skipped while scanning a plugin crate: it holds cargo's own
/// build products, including the artifact this scan measures against.
const CARGO_TARGET_DIR: &str = "target";

/// Where a project's native sources stand against their last completed build
/// for one role.
/// Rust scripts use the Play image publication time; native extensions use
/// their compiled library's modification time.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NativePluginBuildState {
    /// The project declares no native plugin crates and no built library for
    /// the editor, and its feature selection matches the prebuilt child, which
    /// is a client: a server's image is always the project's own.
    /// An unreadable manifest or unresolved plugin graph is reported by Play entry.
    NoPlugins,
    /// A declared plugin has no compiled dynamic library at all, so entering play
    /// would fail outright, or the Play image was never built. A freshly
    /// cloned project is the common case: `target/` is not checked in.
    NeverBuilt { plugin: String },
    /// A published Play image cannot be loaded, for example because its engine
    /// identity changed. Preserve the loader's reason for the rebuild prompt.
    InvalidImage { plugin: String, reason: String },
    /// A plugin source is newer than that plugin's compiled library, so entering
    /// play would run the previously compiled code.
    Stale {
        /// The plugin whose library fell behind, for the caller's reason line.
        plugin: String,
        /// The newest source that outran the build.
        newest_source: PathBuf,
    },
    /// Every declared plugin's sources are at or behind its compiled library.
    Fresh,
}

impl NativePluginBuildState {
    /// Whether a cargo build must run before the compiled libraries match the
    /// project's plugin sources.
    pub fn needs_rebuild(&self) -> bool {
        matches!(
            self,
            Self::NeverBuilt { .. } | Self::InvalidImage { .. } | Self::Stale { .. }
        )
    }
}

/// Compare each declared native plugin crate against the build Play would run
/// as `role`. Only a client's build makes the plugins the editor loads, so only
/// a client's state counts them. Resolves the host dependency graph through
/// Cargo before comparing source timestamps with the artifact selected for each
/// plugin.
///
/// The first plugin found unbuilt or stale is the one reported - the prompt asks
/// a single yes/no question, and one named cause is enough to justify it. A
/// manifest that cannot be loaded or a plugin path that cannot be resolved report
/// `NoPlugins` rather than a guess: the enter itself surfaces those with the full
/// error text.
pub fn native_plugin_build_state(project_dir: &Path, role: RuntimeRole) -> NativePluginBuildState {
    let Ok(manifest) = ProjectManifest::load(project_dir) else {
        return NativePluginBuildState::NoPlugins;
    };
    let Ok(plugins) = resolve_native_plugins_for_target(project_dir, &manifest, TARGET_TRIPLE, role, None, &|| false)
    else {
        return NativePluginBuildState::NoPlugins;
    };
    // A built library needs no Cargo build, only its snapshot in the editor
    // image, whose digest check notices a replaced library.
    let editor_library = manifest
        .native_plugins
        .iter()
        .filter(|(_, plugin)| role == RuntimeRole::Client && plugin.editor && plugin.crate_path().is_none())
        .map(|(key, _)| key)
        .min()
        .cloned();
    let image_pointer = role_image_root(project_dir, role).join("current.json");
    let image = match role {
        RuntimeRole::Client => ProjectPlayImage::load_for_play(project_dir, &manifest, &plugins),
        RuntimeRole::Server => ProjectPlayImage::load_server_for_play(project_dir, &manifest).map(Some),
    };
    match image {
        Ok(None) if plugins.is_empty() && editor_library.is_none() => return NativePluginBuildState::NoPlugins,
        Err(reason) => {
            let plugin = plugins.iter().find(|plugin| plugin.links_script_api).map_or_else(
                || "project-play".to_owned(),
                |plugin| plugin.declared.package_name.clone(),
            );
            return if image_pointer.is_file() {
                NativePluginBuildState::InvalidImage {
                    plugin,
                    reason: reason.to_string(),
                }
            } else {
                NativePluginBuildState::NeverBuilt { plugin }
            };
        }
        Ok(_) => {}
    }

    for plugin in plugins {
        let artifact = if plugin.links_script_api {
            // Identical executable bytes reuse an immutable image, whose
            // timestamp can predate the sources of a successful rebuild.
            image_pointer.clone()
        } else {
            plugin.dylib_path()
        };
        let in_editor = role == RuntimeRole::Client
            && manifest
                .native_plugins
                .get(&plugin.declared.key)
                .is_some_and(|declared| declared.editor);
        let editor_build = in_editor.then(|| modified_time(&editor_native::pointer(project_dir)));
        // Its oldest build decides, when the plugin is built for the editor too.
        let built = match (modified_time(&artifact), editor_build) {
            (Some(built), None) => Some(built),
            (Some(built), Some(Some(editor))) => Some(built.min(editor)),
            _ => None,
        };
        let Some(built) = built else {
            return NativePluginBuildState::NeverBuilt {
                plugin: plugin.declared.package_name.clone(),
            };
        };
        if in_editor && let Err(reason) = EditorNativeImage::load(project_dir) {
            return NativePluginBuildState::InvalidImage {
                plugin: plugin.declared.package_name.clone(),
                reason: reason.to_string(),
            };
        }
        let workspace_inputs = ["Cargo.toml", "Cargo.lock"].into_iter().filter_map(|name| {
            let path = plugin.workspace_root.join(name);
            modified_time(&path).map(|modified| (path, modified))
        });
        let newest_source = newest_plugin_source(&plugin.declared.crate_dir)
            .into_iter()
            .chain(workspace_inputs)
            .max_by_key(|(_, modified)| *modified);
        if let Some((newest_source, source_modified)) = newest_source
            && source_modified > built
        {
            return NativePluginBuildState::Stale {
                plugin: plugin.declared.package_name.clone(),
                newest_source,
            };
        }
    }
    if let Some(plugin) = editor_library {
        match EditorNativeImage::load(project_dir) {
            Ok(Some(_)) => {}
            Ok(None) => return NativePluginBuildState::NeverBuilt { plugin },
            Err(reason) => {
                return NativePluginBuildState::InvalidImage {
                    plugin,
                    reason: reason.to_string(),
                };
            }
        }
    }
    NativePluginBuildState::Fresh
}

/// The most recently modified build input under `crate_dir`, or `None` when the
/// crate holds none the scan recognizes.
fn newest_plugin_source(crate_dir: &Path) -> Option<(PathBuf, SystemTime)> {
    let mut pending = vec![crate_dir.to_path_buf()];
    let mut newest: Option<(PathBuf, SystemTime)> = None;
    while let Some(directory) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_dir() {
                if entry.file_name() != CARGO_TARGET_DIR {
                    pending.push(path);
                }
                continue;
            }
            if !is_plugin_source(&path) {
                continue;
            }
            let Some(modified) = modified_time(&path) else {
                continue;
            };
            if newest.as_ref().is_none_or(|(_, best)| modified > *best) {
                newest = Some((path, modified));
            }
        }
    }
    newest
}

fn is_plugin_source(path: &Path) -> bool {
    let named_source = path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| PLUGIN_SOURCE_FILES.contains(&name));
    named_source
        || path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| {
                PLUGIN_SOURCE_EXTENSIONS.contains(&extension) || NATIVE_SOURCE_EXTENSIONS.contains(&extension)
            })
}

fn modified_time(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}

#[cfg(test)]
#[path = "../tests/project/native_plugin_freshness/mod.rs"]
mod tests;

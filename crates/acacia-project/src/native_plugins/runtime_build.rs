//! Build native extensions and the project's linked Rust Play executable.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::Instant;

use acacia_asset::RuntimeRole;

use crate::manifest::ProjectManifest;

use super::{
    NativePluginError, ResolvedNativePlugin, open_build_lock,
    play_image::{
        PlayImageBuildError, ProjectImageBuild, ProjectImageBuildOptions, ProjectPlayImage, ProjectTestImage,
        ScriptImageMode, build_label,
    },
    resolve_host_native_plugins, resolve_project_dir,
};

/// Build native extensions, the feature-selected Play image when required, and
/// the libraries of plugins opted in to the editor. Returns what Play runs.
/// Cancellation stops the active build; published images remain available until
/// a complete replacement has compiled and emitted its metadata.
pub fn build_runtime_plugins(
    project_dir: &Path,
    manifest: &ProjectManifest,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<Vec<PathBuf>, NativePluginError> {
    let custom_play_features =
        !super::play_image::matches_prebuilt_child(&manifest.build.features.play_cargo_features());
    if manifest.native_plugins.is_empty() && !custom_play_features {
        return Ok(Vec::new());
    }
    let project_dir = resolve_project_dir(project_dir)?;
    let plugins = resolve_plugins(&project_dir, manifest, RuntimeRole::Client, should_cancel)?;
    let scripts = plugins
        .iter()
        .filter(|plugin| plugin.links_script_api)
        .cloned()
        .collect::<Vec<_>>();
    let mut artifacts = Vec::with_capacity(plugins.len());
    for plugin in plugins {
        if plugin.links_script_api {
            continue;
        }
        let artifact =
            build_plugin_library(&project_dir, &plugin, None, should_cancel).map_err(|error| match error {
                NativePluginError::Process(error) => process_failure(&plugin.declared.key, error),
                other => other,
            })?;
        artifacts.push(artifact);
    }
    if custom_play_features || !scripts.is_empty() {
        artifacts.push(build_play_image(&project_dir, &scripts, RuntimeRole::Client, should_cancel)?.executable);
    }
    super::editor_native::build(&project_dir, manifest, should_cancel).map_err(|error| match error {
        NativePluginError::Process(error) => process_failure("editor-native", error),
        other => other,
    })?;
    Ok(artifacts)
}

/// Build the project's Play image for the server and publish it. The image
/// links the script crates the server's features select, and a project without
/// one gets its image too. Cancellation and failures keep the published image,
/// as in [`build_runtime_plugins`].
pub fn build_server_play_image(
    project_dir: &Path,
    manifest: &ProjectManifest,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<ProjectPlayImage, NativePluginError> {
    let project_dir = resolve_project_dir(project_dir)?;
    let mut scripts = resolve_plugins(&project_dir, manifest, RuntimeRole::Server, should_cancel)?;
    scripts.retain(|plugin| plugin.links_script_api);
    build_play_image(&project_dir, &scripts, RuntimeRole::Server, should_cancel)
}

fn resolve_plugins(
    project_dir: &Path,
    manifest: &ProjectManifest,
    role: RuntimeRole,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<Vec<ResolvedNativePlugin>, NativePluginError> {
    resolve_host_native_plugins(project_dir, manifest, role, None, should_cancel).map_err(|error| match error {
        NativePluginError::Process(error) => process_failure(build_label(role), error),
        other => other,
    })
}

/// Compile and publish the Play image of one role with `scripts` linked in.
fn build_play_image(
    project_dir: &Path,
    scripts: &[ResolvedNativePlugin],
    role: RuntimeRole,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<ProjectPlayImage, NativePluginError> {
    let label = build_label(role);
    let failure = |error| play_image_failure(label, error);
    acacia_process_supervisor::check_cancellation(label, None, should_cancel)
        .map_err(|error| process_failure(label, error))?;
    let build = ProjectImageBuild::generate(
        project_dir,
        scripts,
        ProjectImageBuildOptions {
            target: None,
            release: false,
            role,
            mode: ScriptImageMode::Play,
            tests: ProjectTestImage::None,
        },
        None,
        should_cancel,
    )
    .map_err(failure)?;
    let output = run_cancellable_cargo_build(label, build.command().map_err(failure)?, should_cancel)?;
    if !output.status.success() {
        return Err(NativePluginError::BuildFailed {
            plugin: label.to_owned(),
            message: build_failure_message(&output),
        });
    }
    build.publish(None, should_cancel).map_err(failure)
}

/// Build the library Play and the App and Editor test hosts load for `plugin`,
/// a crate that doesn't link the script API, and return its path. A stop, by
/// `should_cancel` or `deadline`, is the process error that names which.
pub fn build_plugin_library(
    project_dir: &Path,
    plugin: &ResolvedNativePlugin,
    deadline: Option<Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<PathBuf, NativePluginError> {
    let project_dir = resolve_project_dir(project_dir)?;
    let key = &plugin.declared.key;
    acacia_process_supervisor::check_cancellation(key, deadline, should_cancel)?;
    let plugin_cache_dir = acacia_paths::project_cache_dir(&project_dir)
        .join("native-plugins")
        .join(key);
    std::fs::create_dir_all(&plugin_cache_dir).map_err(|source| NativePluginError::PrepareBuildDirectory {
        plugin: key.clone(),
        path: plugin_cache_dir.clone(),
        source,
    })?;
    let _build_lock = acacia_process_supervisor::lock_file(
        open_build_lock(key, &plugin_cache_dir.join("build.lock"))?,
        &format!("lock native plugin {key}"),
        deadline,
        should_cancel,
    )?;
    let build_dir = super::shared_build::plugin_directory(&project_dir, None, deadline, should_cancel).map_err(
        |error| match error {
            super::play_image::PlayImageBuildError::Process(error) => NativePluginError::Process(error),
            source => NativePluginError::SharedBuild {
                plugin: key.clone(),
                source: Box::new(source),
            },
        },
    )?;
    let mut command = plugin_command(&project_dir, plugin, &build_dir)?;
    let output = acacia_process_supervisor::run_captured(&mut command, key, deadline, should_cancel)?;
    if !output.status.success() {
        return Err(NativePluginError::BuildFailed {
            plugin: key.clone(),
            message: build_failure_message(&output),
        });
    }
    let library = plugin.dylib_path();
    if !library.is_file() {
        return Err(NativePluginError::MissingArtifact {
            plugin: key.clone(),
            path: library,
        });
    }
    Ok(library)
}

/// Run `command` to completion, draining both pipes on helper threads so a
/// compiler error the size of a screenful cannot deadlock on a full pipe buffer,
/// and killing the child as soon as `should_cancel` turns true.
pub(super) fn run_cancellable_cargo_build(
    plugin: &str,
    mut command: Command,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<Output, NativePluginError> {
    acacia_process_supervisor::run_captured(&mut command, plugin, None, should_cancel)
        .map_err(|error| process_failure(plugin, error))
}

fn process_failure(plugin: &str, error: acacia_process_supervisor::ProcessRunError) -> NativePluginError {
    match error.kind {
        acacia_process_supervisor::ProcessRunErrorKind::Canceled if error.cleanup_complete => {
            NativePluginError::BuildCancelled {
                plugin: plugin.to_owned(),
            }
        }
        acacia_process_supervisor::ProcessRunErrorKind::Spawn => NativePluginError::CargoUnavailable {
            plugin: plugin.to_owned(),
            source: std::io::Error::other(error),
        },
        _ => NativePluginError::BuildFailed {
            plugin: plugin.to_owned(),
            message: error.to_string(),
        },
    }
}

/// Cargo writes diagnostics to stderr, but a plugin whose build script prints to
/// stdout can fail with an empty stderr, so fall back rather than report nothing.
fn build_failure_message(output: &Output) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr);
    if stderr.trim().is_empty() {
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    } else {
        stderr.trim().to_string()
    }
}

#[cfg(all(test, unix))]
#[path = "../tests/native_plugins/runtime_process.rs"]
mod tests;

fn play_image_failure(label: &str, error: PlayImageBuildError) -> NativePluginError {
    match error {
        PlayImageBuildError::Process(error) => process_failure(label, error),
        PlayImageBuildError::Toolchain(error) => NativePluginError::Toolchain(error),
        PlayImageBuildError::NativePlugin(error) => *error,
        other => NativePluginError::BuildFailed {
            plugin: label.to_owned(),
            message: other.to_string(),
        },
    }
}

fn plugin_command(
    project_dir: &Path,
    plugin: &ResolvedNativePlugin,
    build_dir: &super::SharedBuildDir,
) -> Result<Command, NativePluginError> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let mut command = Command::new(cargo);
    // The target directory is the one `ResolvedNativePlugin::dylib_path`
    // reads, so it is pinned to the resolved directory. An inherited
    // `CARGO_BUILD_TARGET` diverts the library exactly the other way - it moves
    // the output under a target triple - so the host build documented above is
    // restored by clearing it rather than by passing `--target`.
    command
        .arg("build")
        .arg("--target-dir")
        .arg(&plugin.target_directory)
        .env("CARGO_BUILD_BUILD_DIR", build_dir.path())
        .env_remove("CARGO_BUILD_TARGET")
        .current_dir(&plugin.declared.crate_dir);
    // Play mode runs the client half of a project, so the plugin must be
    // compiled without the server role's environment and features.
    plugin.declared.configure_build(&mut command, RuntimeRole::Client);
    acacia_engine_identity::toolchain::configure(&mut command, &project_dir.join("engine"))
        .map_err(NativePluginError::Toolchain)?;
    Ok(command)
}

#[cfg(test)]
#[path = "../tests/native_plugins/runtime_build/toolchain.rs"]
mod toolchain_tests;

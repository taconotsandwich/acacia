//! Building a project's native plugin crates for the *runtime* - the artifacts
//! entering play mode loads.
//!
//! This is deliberately not the importer path next door. `prepare_host_importer_artifacts`
//! builds importers into a content-addressed cache under `.acacia-cache`, because
//! the editor's importer host must load an immutable, digest-pinned copy. Play
//! mode loads the plugin's ordinary dev artifact straight out of the crate's own
//! `target/debug`, so that is what this writes: the host's own target triple with
//! no `--target`, and a `--target-dir` pinned to the crate's own `target`, which
//! puts the library at exactly the path the play backend resolves with
//! `acacia_dylib::dylib_output_path`.

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::manifest::ProjectManifest;

use super::{
    configure_native_plugin_server_build, open_build_lock, resolve_native_plugins_at,
    resolve_project_dir, NativePluginError,
};

/// How long to sleep between polls of a running cargo child. Short enough that a
/// cancelled editor job kills the compile promptly, long enough not to spin.
const BUILD_POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Build every native plugin crate the project declares, in place, and return the
/// dev dynamic libraries play mode will load.
///
/// Runtime-only plugins and importers are built alike: play loads every declared
/// plugin, so skipping one only moves the failure to the enter. Each crate builds
/// under its own `.acacia-cache/native-plugins/<key>/build.lock`, so two editors
/// (or an editor and the CLI) racing on the same project serialize instead of
/// tripping over cargo's own directory locks with a confusing message.
///
/// `should_cancel` is polled before each crate and while its cargo child runs, so
/// a cancelled build job kills the compiler rather than waiting it out. A project
/// with no `[native_plugins]` returns immediately without touching the filesystem.
pub fn build_runtime_plugin_dylibs(
    project_dir: &Path,
    manifest: &ProjectManifest,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<Vec<PathBuf>, NativePluginError> {
    if manifest.native_plugins.is_empty() {
        return Ok(Vec::new());
    }
    let project_dir = resolve_project_dir(project_dir)?;
    let plugins = resolve_native_plugins_at(&project_dir, manifest, true)?;
    let mut artifacts = Vec::with_capacity(plugins.len());
    for plugin in plugins {
        if should_cancel() {
            return Err(NativePluginError::BuildCancelled { plugin: plugin.key });
        }
        let plugin_cache_dir = project_dir
            .join(".acacia-cache")
            .join("native-plugins")
            .join(&plugin.key);
        std::fs::create_dir_all(&plugin_cache_dir).map_err(|source| {
            NativePluginError::PrepareBuildDirectory {
                plugin: plugin.key.clone(),
                path: plugin_cache_dir.clone(),
                source,
            }
        })?;
        let build_lock_path = plugin_cache_dir.join("build.lock");
        let build_lock = open_build_lock(&plugin.key, &build_lock_path)?;
        build_lock
            .lock()
            .map_err(|source| NativePluginError::LockBuild {
                plugin: plugin.key.clone(),
                path: build_lock_path,
                source,
            })?;

        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
        let mut command = Command::new(cargo);
        // The target directory is pinned rather than left to cargo's default:
        // an inherited `CARGO_TARGET_DIR`, or a `build.target-dir` in a cargo
        // config above the crate, would otherwise divert the library away from
        // the one path the play backend looks in, and play would keep reporting
        // an unbuilt plugin after a successful build. An inherited
        // `CARGO_BUILD_TARGET` diverts it exactly the same way - it moves the
        // output under a target triple - so the host build documented above is
        // restored by clearing it rather than by passing `--target`.
        command
            .arg("build")
            .arg("--target-dir")
            .arg(plugin.crate_dir.join("target"))
            .env_remove("CARGO_BUILD_TARGET")
            .current_dir(&plugin.crate_dir);
        // Play mode runs the client half of a project, so the plugin must be
        // compiled without the server role's environment and features.
        configure_native_plugin_server_build(&mut command, &plugin.cargo_manifest, false);
        let output = run_cancellable_cargo_build(&plugin.key, command, should_cancel)?;
        if !output.status.success() {
            return Err(NativePluginError::BuildFailed {
                plugin: plugin.key,
                message: build_failure_message(&output),
            });
        }

        let artifact =
            acacia_dylib::dylib_output_path(&plugin.crate_dir, &plugin.library_name, "debug");
        if !artifact.is_file() {
            return Err(NativePluginError::MissingArtifact {
                plugin: plugin.key,
                path: artifact,
            });
        }
        artifacts.push(artifact);
    }
    Ok(artifacts)
}

/// Run `command` to completion, draining both pipes on helper threads so a
/// compiler error the size of a screenful cannot deadlock on a full pipe buffer,
/// and killing the child as soon as `should_cancel` turns true.
fn run_cancellable_cargo_build(
    plugin: &str,
    mut command: Command,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<Output, NativePluginError> {
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|source| NativePluginError::CargoUnavailable {
            plugin: plugin.to_owned(),
            source,
        })?;
    let stdout = drain_pipe(child.stdout.take());
    let stderr = drain_pipe(child.stderr.take());

    let status = loop {
        let exited = child
            .try_wait()
            .map_err(|source| NativePluginError::CargoUnavailable {
                plugin: plugin.to_owned(),
                source,
            })?;
        if let Some(status) = exited {
            break status;
        }
        if should_cancel() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(NativePluginError::BuildCancelled {
                plugin: plugin.to_owned(),
            });
        }
        std::thread::sleep(BUILD_POLL_INTERVAL);
    };

    Ok(Output {
        status,
        stdout: joined_pipe(stdout),
        stderr: joined_pipe(stderr),
    })
}

fn drain_pipe<R: Read + Send + 'static>(pipe: Option<R>) -> JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut buffer = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut buffer);
        }
        buffer
    })
}

fn joined_pipe(reader: JoinHandle<Vec<u8>>) -> Vec<u8> {
    reader.join().unwrap_or_default()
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

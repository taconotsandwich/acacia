//! Build native extensions and the project's linked Rust Play executable.

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::manifest::ProjectManifest;

use super::{
    configure_native_plugin_server_build, open_build_lock, resolve_native_plugins,
    resolve_project_dir, NativePluginError,
};

/// How long to sleep between polls of a running cargo child. Short enough that a
/// cancelled editor job kills the compile promptly, long enough not to spin.
const BUILD_POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Build native extensions and one executable linking the project's Rust scripts.
/// Cancellation stops the active build; published images remain available until
/// a complete replacement has compiled and emitted its metadata.
pub fn build_runtime_plugins(
    project_dir: &Path,
    manifest: &ProjectManifest,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<Vec<PathBuf>, NativePluginError> {
    if manifest.native_plugins.is_empty() {
        return Ok(Vec::new());
    }
    let project_dir = resolve_project_dir(project_dir)?;
    let plugins = resolve_native_plugins(&project_dir, manifest)?;
    let scripts = plugins
        .iter()
        .filter(|plugin| plugin.carries_rust_scripts)
        .cloned()
        .collect::<Vec<_>>();
    let mut artifacts = Vec::with_capacity(plugins.len());
    for plugin in plugins {
        if plugin.carries_rust_scripts {
            continue;
        }
        if should_cancel() {
            return Err(NativePluginError::BuildCancelled { plugin: plugin.key });
        }
        let plugin_cache_dir = acacia_paths::project_cache_dir(&project_dir)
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
    if !scripts.is_empty() {
        if should_cancel() {
            return Err(NativePluginError::BuildCancelled {
                plugin: "project-play".to_owned(),
            });
        }
        let image = super::play_image::ProjectImageBuild::generate(
            &project_dir,
            &scripts,
            None,
            false,
            false,
            super::play_image::ScriptImageMode::Play,
        )
        .map_err(|message| NativePluginError::BuildFailed {
            plugin: "project-play".to_owned(),
            message,
        })?;
        let output = run_cancellable_cargo_build("project-play", image.command(), should_cancel)?;
        if !output.status.success() {
            return Err(NativePluginError::BuildFailed {
                plugin: "project-play".to_owned(),
                message: build_failure_message(&output),
            });
        }
        if should_cancel() {
            return Err(NativePluginError::BuildCancelled {
                plugin: "project-play".to_owned(),
            });
        }
        let image = image
            .publish()
            .map_err(|message| NativePluginError::BuildFailed {
                plugin: "project-play".to_owned(),
                message,
            })?;
        artifacts.push(image.executable);
    }
    Ok(artifacts)
}

/// Run `command` to completion, draining both pipes on helper threads so a
/// compiler error the size of a screenful cannot deadlock on a full pipe buffer,
/// and killing the child as soon as `should_cancel` turns true.
pub(super) fn run_cancellable_cargo_build(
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

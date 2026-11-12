//! Build a native plugin crate for this machine and publish it as an immutable
//! snapshot, for the tools that load it in their own process: the import worker
//! and the editor.

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::Command,
};

use acacia_asset::{Sha256Digest, hash_file};
use acacia_dylib::importer_dependencies::{
    ImporterDependencyError, validate_importer_dependencies,
};

use crate::manifest::ProjectManifest;

use super::{
    HostPluginArtifact, HostPluginRole, NativePluginError, ResolvedNativePlugin, open_build_lock,
    resolve_native_plugins_at, resolve_project_dir, rustc_host_target, validate_host_target,
};

pub fn prepare_host_importer_artifacts(
    project_dir: &Path,
    manifest: &ProjectManifest,
    role: HostPluginRole,
    deadline: Option<std::time::Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<Vec<HostPluginArtifact>, NativePluginError> {
    acacia_process_supervisor::check_cancellation(
        "prepare native importers",
        deadline,
        should_cancel,
    )?;
    let project_dir = resolve_project_dir(project_dir)?;
    let importer_plugins =
        resolve_native_plugins_at(&project_dir, manifest, |dependency| dependency.importers)?;
    if importer_plugins.is_empty() {
        return Ok(Vec::new());
    }

    let host_target = rustc_host_target(deadline, should_cancel)?;
    validate_host_target(&host_target)?;
    let mut artifacts = Vec::with_capacity(importer_plugins.len());
    for plugin in importer_plugins {
        if !plugin.declares_cdylib() {
            return Err(NativePluginError::MissingImporterCdylib {
                plugin: plugin.key,
                path: plugin.crate_dir.join("Cargo.toml"),
            });
        }
        artifacts.push(build_host_artifact(
            &project_dir,
            plugin,
            &host_target,
            role,
            validate_importer_dependencies,
            deadline,
            should_cancel,
        )?);
    }
    Ok(artifacts)
}

/// Compile `plugin` for `host_target` and publish its library under its digest,
/// once `dependencies` accepts what the library links. A plugin both the import
/// worker and the editor load is compiled once.
pub(super) fn build_host_artifact(
    project_dir: &Path,
    plugin: ResolvedNativePlugin,
    host_target: &str,
    role: HostPluginRole,
    dependencies: fn(&Path) -> Result<(), ImporterDependencyError>,
    deadline: Option<std::time::Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<HostPluginArtifact, NativePluginError> {
    acacia_process_supervisor::check_cancellation(
        "prepare native plugin",
        deadline,
        should_cancel,
    )?;
    let plugin_cache_dir = acacia_paths::project_cache_dir(project_dir)
        .join("native-host")
        .join(&plugin.key);
    std::fs::create_dir_all(&plugin_cache_dir).map_err(|source| {
        NativePluginError::PrepareBuildDirectory {
            plugin: plugin.key.clone(),
            path: plugin_cache_dir.clone(),
            source,
        }
    })?;
    let build_lock_path = plugin_cache_dir.join("build.lock");
    let _build_lock = acacia_process_supervisor::lock_file(
        open_build_lock(&plugin.key, &build_lock_path)?,
        "lock native plugin build",
        deadline,
        should_cancel,
    )?;

    let target_dir = plugin_cache_dir.join("target");
    let mut command = importer_command(project_dir, &plugin, host_target, &target_dir, role)?;
    let output = acacia_process_supervisor::run_captured(
        &mut command,
        "build native plugin",
        deadline,
        should_cancel,
    )?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let message = if stderr.trim().is_empty() {
            stdout.trim().to_string()
        } else {
            stderr.trim().to_string()
        };
        return Err(NativePluginError::BuildFailed {
            plugin: plugin.key,
            message,
        });
    }

    let artifact_path = target_dir
        .join(host_target)
        .join("debug")
        .join(acacia_dylib::dylib_filename(&plugin.library_name));
    if !artifact_path.is_file() {
        return Err(NativePluginError::MissingArtifact {
            plugin: plugin.key,
            path: artifact_path,
        });
    }
    acacia_process_supervisor::check_cancellation(
        "publish native plugin",
        deadline,
        should_cancel,
    )?;
    let (snapshot_path, library_sha256) = snapshot_host_artifact(
        &plugin.key,
        &artifact_path,
        &plugin_cache_dir.join("artifacts"),
        dependencies,
    )?;
    Ok(HostPluginArtifact {
        key: plugin.key,
        package_name: plugin.package_name,
        path: snapshot_path,
        library_sha256,
    })
}

fn snapshot_host_artifact(
    plugin: &str,
    artifact_path: &Path,
    snapshot_root: &Path,
    dependencies: fn(&Path) -> Result<(), ImporterDependencyError>,
) -> Result<(PathBuf, Sha256Digest), NativePluginError> {
    dependencies(artifact_path).map_err(|source| {
        NativePluginError::UnsupportedImporterDependencies {
            plugin: plugin.into(),
            source,
        }
    })?;
    let digest = host_artifact_digest(plugin, artifact_path)?;
    let snapshot_dir = snapshot_root.join(digest.as_str());
    std::fs::create_dir_all(&snapshot_dir).map_err(|source| {
        NativePluginError::SnapshotArtifact {
            plugin: plugin.to_owned(),
            path: snapshot_dir.clone(),
            source,
        }
    })?;
    let filename = artifact_path
        .file_name()
        .expect("a Cargo dynamic library path always has a file name");
    let snapshot_path = snapshot_dir.join(filename);
    if snapshot_path.exists() {
        let existing_digest = host_artifact_digest(plugin, &snapshot_path)?;
        if existing_digest == digest {
            return Ok((snapshot_path, digest));
        }
        return Err(NativePluginError::SnapshotDigestMismatch {
            plugin: plugin.to_owned(),
            path: snapshot_path,
            expected: digest,
            actual: existing_digest,
        });
    }

    let temporary_path = snapshot_dir.join(format!(".{}.tmp", filename.to_string_lossy()));
    std::fs::copy(artifact_path, &temporary_path).map_err(|source| {
        NativePluginError::SnapshotArtifact {
            plugin: plugin.to_owned(),
            path: temporary_path.clone(),
            source,
        }
    })?;
    std::fs::rename(&temporary_path, &snapshot_path).map_err(|source| {
        NativePluginError::SnapshotArtifact {
            plugin: plugin.to_owned(),
            path: snapshot_path.clone(),
            source,
        }
    })?;
    let snapshot_digest = host_artifact_digest(plugin, &snapshot_path)?;
    if snapshot_digest != digest {
        return Err(NativePluginError::SnapshotDigestMismatch {
            plugin: plugin.to_owned(),
            path: snapshot_path,
            expected: digest,
            actual: snapshot_digest,
        });
    }
    Ok((snapshot_path, digest))
}

fn host_artifact_digest(plugin: &str, path: &Path) -> Result<Sha256Digest, NativePluginError> {
    hash_file(path).map_err(|source| NativePluginError::SnapshotArtifact {
        plugin: plugin.to_owned(),
        path: path.to_path_buf(),
        source,
    })
}

pub(super) fn importer_command(
    project_dir: &Path,
    plugin: &ResolvedNativePlugin,
    host_target: &str,
    target_dir: &Path,
    role: HostPluginRole,
) -> Result<Command, NativePluginError> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let mut command = Command::new(cargo);
    command
        .arg("build")
        .arg("--manifest-path")
        .arg(plugin.crate_dir.join("Cargo.toml"))
        .arg("--target")
        .arg(host_target)
        .arg("--target-dir")
        .arg(target_dir)
        .current_dir(&plugin.crate_dir);
    plugin.configure_build(&mut command, role == HostPluginRole::Server);
    acacia_engine_identity::toolchain::configure(&mut command, &project_dir.join("engine"))
        .map_err(NativePluginError::Toolchain)?;
    Ok(command)
}

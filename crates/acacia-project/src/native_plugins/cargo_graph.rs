use std::{ffi::OsString, process::Command};

use camino::{Utf8Path, Utf8PathBuf};
use cargo_metadata::Metadata;

use acacia_asset::RuntimeRole;

use super::{DeclaredNativePlugin, NativePluginError};

/// What `cargo metadata` and `cargo tree` say about a plugin crate.
#[derive(Debug)]
pub(super) struct PluginGraph {
    pub scripts: bool,
    pub workspace_root: Utf8PathBuf,
    pub target_directory: Utf8PathBuf,
}

pub(super) fn resolve(
    project_dir: &std::path::Path,
    plugin: &DeclaredNativePlugin,
    target: &str,
    role: RuntimeRole,
    deadline: Option<std::time::Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<PluginGraph, NativePluginError> {
    resolve_with(project_dir, plugin, target, role, deadline, should_cancel, || {
        metadata_command(project_dir, plugin)
    })
}

/// [`resolve`] with the `cargo metadata` invocation given, built once the
/// manifest path is known to be usable, so a test pins the environment Cargo
/// reads the target directory from.
fn resolve_with(
    project_dir: &std::path::Path,
    plugin: &DeclaredNativePlugin,
    target: &str,
    role: RuntimeRole,
    deadline: Option<std::time::Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
    metadata_command: impl FnOnce() -> Result<Command, NativePluginError>,
) -> Result<PluginGraph, NativePluginError> {
    let error = |message: String| NativePluginError::ScriptDependencies {
        plugin: plugin.key.clone(),
        message,
    };
    let run = |command: &mut Command| {
        let output = acacia_process_supervisor::run_captured(
            command,
            &format!("resolve native script graph {}", plugin.key),
            deadline,
            should_cancel,
        )?;
        if !output.status.success() {
            return Err(error(String::from_utf8_lossy(&output.stderr).trim().to_owned()));
        }
        Ok(output.stdout)
    };
    let manifest = plugin.crate_dir.join("Cargo.toml");
    let manifest = Utf8Path::from_path(&manifest)
        .ok_or_else(|| error(format!("Cargo manifest path is not UTF-8: {manifest:?}")))?;
    let expected_manifest = manifest
        .canonicalize()
        .unwrap_or_else(|_| manifest.as_std_path().to_path_buf());
    let mut metadata_command = metadata_command()?;
    let metadata: Metadata = serde_json::from_slice(&run(&mut metadata_command)?)
        .map_err(|failure| error(format!("invalid cargo metadata: {failure}")))?;
    let workspace = metadata.workspace_root.as_std_path();
    let project_workspace = crate::cargo_workspace::root(project_dir);
    if workspace.canonicalize().ok() != project_workspace.canonicalize().ok() {
        return Err(error(format!(
            "native plugin '{}' must be a member of the project workspace {}",
            plugin.key,
            project_workspace.join("Cargo.toml").display()
        )));
    }
    let package = metadata
        .packages
        .iter()
        .find(|package| {
            package.name == plugin.package_name
                && package.manifest_path.canonicalize().ok().as_ref() == Some(&expected_manifest)
        })
        .ok_or_else(|| error(format!("Cargo did not resolve {manifest}")))?;
    // Metadata's resolve graph unifies features across the entire workspace.
    // Ask Cargo for this package's normal edges so an unrelated member cannot
    // enable its optional script dependency. Package IDs and the workspace root
    // still come from the versioned metadata format.
    let mut command = tree_command(project_dir, plugin, &package.id, target, role)?;
    let tree =
        String::from_utf8(run(&mut command)?).map_err(|failure| error(format!("invalid cargo tree: {failure}")))?;
    let mut packages = tree.lines().filter_map(|line| line.split_whitespace().next());
    if packages.next() != Some(plugin.package_name.as_str()) {
        return Err(error(format!("Cargo returned no tree for {}", package.name)));
    }
    let scripts = packages.any(|name| name == "acacia-script-rs");
    Ok(PluginGraph {
        scripts,
        workspace_root: metadata.workspace_root,
        target_directory: metadata.target_directory,
    })
}

#[cfg(test)]
#[path = "../tests/native_plugins/cargo_graph.rs"]
mod tests;

fn metadata_command(
    project_dir: &std::path::Path,
    plugin: &DeclaredNativePlugin,
) -> Result<Command, NativePluginError> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let mut command = Command::new(cargo);
    command
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .arg("--manifest-path")
        .arg("Cargo.toml")
        .current_dir(&plugin.crate_dir);
    acacia_engine_identity::toolchain::configure(&mut command, &project_dir.join("engine"))
        .map_err(NativePluginError::Toolchain)?;
    Ok(command)
}

fn tree_command(
    project_dir: &std::path::Path,
    plugin: &DeclaredNativePlugin,
    package: &cargo_metadata::PackageId,
    target: &str,
    role: RuntimeRole,
) -> Result<Command, NativePluginError> {
    let mut command = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo")));
    command
        .args([
            "tree",
            "--depth",
            "1",
            "--edges",
            "normal",
            "--prefix",
            "none",
            "--format",
            "{p}",
            "--no-dedupe",
            "--color",
            "never",
        ])
        .arg("--manifest-path")
        .arg("Cargo.toml")
        .arg("--package")
        .arg(package.to_string())
        .arg("--target")
        .arg(target)
        .current_dir(&plugin.crate_dir);
    plugin.configure_build(&mut command, role);
    acacia_engine_identity::toolchain::configure(&mut command, &project_dir.join("engine"))
        .map_err(NativePluginError::Toolchain)?;
    Ok(command)
}

#[cfg(test)]
#[path = "../tests/native_plugins/cargo_graph/toolchain.rs"]
mod toolchain_tests;

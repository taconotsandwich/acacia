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
    pub engine_root: std::path::PathBuf,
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
            &[],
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
    let tree = |query: &[&str]| {
        let mut command = tree_command(project_dir, plugin, &package.id, target, role, query)?;
        String::from_utf8(run(&mut command)?).map_err(|failure| error(format!("invalid cargo tree: {failure}")))
    };
    let dependencies = tree(&DIRECT_DEPENDENCIES)?;
    // Each line is `{p}|{f}`: the package, then the features Cargo turned on
    // for it. A feature name holds no `|`, so the last one splits the two.
    let mut packages = dependencies.lines().filter_map(|line| {
        let (package, features) = line.rsplit_once('|')?;
        Some((package.split_whitespace().next()?, features))
    });
    if packages.next().map(|(name, _)| name) != Some(plugin.package_name.as_str()) {
        return Err(error(format!("Cargo returned no tree for {}", package.name)));
    }
    let (mut script_crate, mut facade_script) = (false, false);
    for (name, features) in packages {
        script_crate |= name == super::SCRIPT_API;
        facade_script |= name == super::FACADE
            && features
                .split(',')
                .any(|feature| feature == super::FACADE_SCRIPT_FEATURE);
    }
    // Cargo unifies a dependency's features across the graph, so another crate
    // the plugin depends on may be what turned the facade's `script` on. Only
    // the plugin's own turning it on counts, as only its own dependency on
    // `acacia-script-rs` does.
    let scripts =
        script_crate || (facade_script && turns_on_facade_script(&tree(&FACADE_FEATURES)?, &plugin.package_name));
    Ok(PluginGraph {
        scripts,
        engine_root: super::engine_source::spelled_root(&metadata.packages, &acacia_paths::engine_source_root()),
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

/// The `cargo tree` query for a plugin's direct normal dependencies, one per
/// line as `{p}|{f}`, after the plugin itself.
const DIRECT_DEPENDENCIES: [&str; 8] = [
    "--depth", "1", "--edges", "normal", "--prefix", "none", "--format", "{p}|{f}",
];

/// The `cargo tree` query for what turns each of the facade's features on: the
/// inverted feature tree of `acacia`, two levels deep, each line prefixed with
/// its depth.
const FACADE_FEATURES: [&str; 10] = [
    "--depth",
    "2",
    "--edges",
    "normal,features",
    "--invert",
    super::FACADE,
    "--prefix",
    "depth",
    "--format",
    "{p}",
];

/// Whether `package` itself turns on the facade's `script` feature in `tree`,
/// the output of the [`FACADE_FEATURES`] query: under the `script` feature node
/// at depth 1, the package, through its dependency, or one of its own features
/// at depth 2.
fn turns_on_facade_script(tree: &str, package: &str) -> bool {
    let script = format!("{} feature \"{}\"", super::FACADE, super::FACADE_SCRIPT_FEATURE);
    let mut under_script = false;
    for line in tree.lines() {
        let (depth, node) = line.split_at(line.bytes().take_while(u8::is_ascii_digit).count());
        match depth {
            "1" => under_script = node == script,
            "2" if under_script && node.split_whitespace().next() == Some(package) => return true,
            _ => {}
        }
    }
    false
}

/// `cargo tree` for `package` on `target` with the plugin's build features,
/// asking `query`.
fn tree_command(
    project_dir: &std::path::Path,
    plugin: &DeclaredNativePlugin,
    package: &cargo_metadata::PackageId,
    target: &str,
    role: RuntimeRole,
    query: &[&str],
) -> Result<Command, NativePluginError> {
    let mut command = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo")));
    command
        .arg("tree")
        .args(query)
        .args(["--no-dedupe", "--color", "never"])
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

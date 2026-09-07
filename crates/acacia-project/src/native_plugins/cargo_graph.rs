use std::{collections::HashMap, ffi::OsString, path::PathBuf, process::Command};

use cargo_metadata::{DependencyKind, Metadata};

use super::{configure_native_plugin_server_build, NativePluginError, ResolvedNativePlugin};

pub(super) fn resolve(
    plugin: &ResolvedNativePlugin,
    target: &str,
    server: bool,
) -> Result<(bool, PathBuf), NativePluginError> {
    let error = |message: String| NativePluginError::ScriptDependencies {
        plugin: plugin.key.clone(),
        message,
    };
    let manifest = plugin.crate_dir.join("Cargo.toml");
    let expected_manifest = std::fs::canonicalize(&manifest).unwrap_or_else(|_| manifest.clone());
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let mut command = Command::new(cargo);
    command
        .arg("metadata")
        .arg("--format-version")
        .arg("1")
        .arg("--manifest-path")
        .arg(&manifest)
        .arg("--filter-platform")
        .arg(target)
        .current_dir(&plugin.crate_dir);
    configure_native_plugin_server_build(&mut command, &plugin.cargo_manifest, server);
    let output = command
        .output()
        .map_err(|failure| error(failure.to_string()))?;
    if !output.status.success() {
        return Err(error(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ));
    }
    let metadata: Metadata = serde_json::from_slice(&output.stdout)
        .map_err(|failure| error(format!("invalid cargo metadata: {failure}")))?;
    let package = metadata
        .packages
        .iter()
        .find(|package| {
            package.name == plugin.package_name
                && std::fs::canonicalize(&package.manifest_path).ok().as_ref()
                    == Some(&expected_manifest)
        })
        .ok_or_else(|| error(format!("Cargo did not resolve {}", manifest.display())))?;
    let resolve = metadata
        .resolve
        .as_ref()
        .ok_or_else(|| error("Cargo returned no resolve graph".to_owned()))?;
    let node = resolve
        .nodes
        .iter()
        .find(|node| node.id == package.id)
        .ok_or_else(|| {
            error(format!(
                "Cargo returned no resolve node for {}",
                package.name
            ))
        })?;
    let names = metadata
        .packages
        .iter()
        .map(|package| (&package.id, package.name.as_ref()))
        .collect::<HashMap<_, _>>();
    let scripts = node.deps.iter().any(|dependency| {
        (dependency.dep_kinds.is_empty()
            || dependency
                .dep_kinds
                .iter()
                .any(|kind| kind.kind == DependencyKind::Normal))
            && names.get(&dependency.pkg).copied() == Some("acacia-script-rs")
    });
    Ok((scripts, metadata.workspace_root.into_std_path_buf()))
}

#[cfg(test)]
#[path = "../tests/native_plugins/cargo_graph.rs"]
mod tests;

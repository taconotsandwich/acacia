use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    path::Path,
    process::Command,
};

use cargo_metadata::{
    DepKindInfo, DependencyKind, Metadata, Node, NodeDep, Package, PackageId, Resolve,
};

use crate::platform::{GraphicsBackend, TargetPlatform};

use super::{BuildContext, CliError};

pub(super) fn plugin_directly_depends_on_rust_scripts(
    crate_dir: &Path,
    package_name: &str,
    cargo_manifest: &toml::Value,
    target: TargetPlatform,
    server: bool,
) -> Result<bool, CliError> {
    let manifest_path = crate_dir.join("Cargo.toml");
    let mut command = cargo_metadata_command(&manifest_path, target);
    acacia_project::native_plugins::configure_native_plugin_server_build(
        &mut command,
        cargo_manifest,
        server,
    );
    let metadata = run_cargo_metadata(
        &mut command,
        &format!("native plugin '{package_name}' dependency graph"),
    )
    .map_err(|error| super::native_plugins::explain_engine_checkout(crate_dir, error))?;
    let package_id = package_id(&metadata, &manifest_path, package_name)?;
    has_direct_normal_dependency(&metadata, &package_id, "acacia-script-rs")
}

pub(super) fn validate_release_host_graph(
    ctx: &BuildContext,
    host_manifest_path: &Path,
) -> Result<(), CliError> {
    let mut command = cargo_metadata_command(host_manifest_path, ctx.target);
    let metadata = run_cargo_metadata(&mut command, "generated release host graph")?;
    let host_id = package_id(&metadata, host_manifest_path, "acacia-runtime-host")?;
    validate_release_graph(&metadata, &host_id, ctx.target)?;
    Ok(())
}

fn cargo_metadata_command(manifest_path: &Path, target: TargetPlatform) -> Command {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let mut command = Command::new(cargo);
    command
        .arg("metadata")
        .arg("--format-version")
        .arg("1")
        .arg("--manifest-path")
        .arg(manifest_path)
        .arg("--filter-platform")
        .arg(target.rust_target());
    command
}

fn run_cargo_metadata(command: &mut Command, description: &str) -> Result<Metadata, CliError> {
    let output = command.output().map_err(|error| {
        CliError::Other(format!(
            "failed to resolve {description} with cargo metadata: {error}"
        ))
    })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(CliError::Other(format!(
            "failed to resolve {description} with cargo metadata:\n{}",
            stderr.trim()
        )));
    }
    serde_json::from_slice(&output.stdout).map_err(|error| {
        CliError::Other(format!(
            "cargo metadata returned invalid JSON for {description}: {error}"
        ))
    })
}

fn package_id(
    metadata: &Metadata,
    manifest_path: &Path,
    package_name: &str,
) -> Result<PackageId, CliError> {
    let expected =
        std::fs::canonicalize(manifest_path).unwrap_or_else(|_| manifest_path.to_path_buf());
    metadata
        .packages
        .iter()
        .find(|package| {
            package.name == package_name
                && std::fs::canonicalize(package.manifest_path.as_std_path())
                    .unwrap_or_else(|_| package.manifest_path.as_std_path().to_path_buf())
                    == expected
        })
        .map(|package| package.id.clone())
        .ok_or_else(|| {
            CliError::Other(format!(
                "cargo metadata did not resolve package '{package_name}' from {}",
                manifest_path.display()
            ))
        })
}

fn resolve(metadata: &Metadata) -> Result<&Resolve, CliError> {
    metadata
        .resolve
        .as_ref()
        .ok_or_else(|| CliError::Other("cargo metadata returned no resolve graph".to_string()))
}

fn node<'a>(metadata: &'a Metadata, id: &PackageId) -> Result<&'a Node, CliError> {
    resolve(metadata)?
        .nodes
        .iter()
        .find(|node| node.id == *id)
        .ok_or_else(|| CliError::Other(format!("cargo metadata resolve graph has no node '{id}'")))
}

fn has_direct_normal_dependency(
    metadata: &Metadata,
    package_id: &PackageId,
    dependency_name: &str,
) -> Result<bool, CliError> {
    let package_names = metadata
        .packages
        .iter()
        .map(|package| (package.id.clone(), package.name.as_ref()))
        .collect::<HashMap<_, _>>();
    Ok(node(metadata, package_id)?.deps.iter().any(|dependency| {
        dependency_is_normal(dependency)
            && package_names.get(&dependency.pkg).copied() == Some(dependency_name)
    }))
}

fn normal_closure(
    metadata: &Metadata,
    root_id: &PackageId,
) -> Result<HashSet<PackageId>, CliError> {
    let mut closure = HashSet::new();
    let mut pending = vec![root_id.clone()];
    while let Some(id) = pending.pop() {
        if !closure.insert(id.clone()) {
            continue;
        }
        for dependency in &node(metadata, &id)?.deps {
            if dependency_is_normal(dependency) {
                pending.push(dependency.pkg.clone());
            }
        }
    }
    Ok(closure)
}

fn dependency_is_normal(dependency: &NodeDep) -> bool {
    dependency.dep_kinds.is_empty()
        || dependency
            .dep_kinds
            .iter()
            .any(|kind: &DepKindInfo| kind.kind == DependencyKind::Normal)
}

fn validate_release_graph(
    metadata: &Metadata,
    root_id: &PackageId,
    target: TargetPlatform,
) -> Result<(), CliError> {
    let closure = normal_closure(metadata, root_id)?;
    let packages = metadata
        .packages
        .iter()
        .map(|package| (package.id.clone(), package))
        .collect::<HashMap<PackageId, &Package>>();
    let nodes = resolve(metadata)?
        .nodes
        .iter()
        .map(|node| (node.id.clone(), node))
        .collect::<HashMap<_, _>>();

    let mut names = HashSet::new();
    for id in &closure {
        let package = packages.get(id).ok_or_else(|| {
            CliError::Other(format!("cargo metadata has no package record for '{id}'"))
        })?;
        let node = nodes.get(id).ok_or_else(|| {
            CliError::Other(format!("cargo metadata has no resolve node for '{id}'"))
        })?;
        names.insert(package.name.as_ref());

        if let Some(reason) = forbidden_release_package(package.name.as_ref()) {
            return release_graph_error(&format!("{reason} package '{}'", package.name));
        }
        for feature in &node.features {
            let feature = feature.as_ref();
            let forbidden = feature == "authoring"
                || feature == "hot-reload"
                || feature.starts_with("editor-")
                || (package.name == "acacia-dylib" && feature == "loader")
                || (matches!(package.name.as_ref(), "acacia-app" | "acacia-runtime")
                    && feature == "native-plugin-dylib");
            if forbidden {
                return release_graph_error(&format!("feature '{}::{}'", package.name, feature));
            }
        }
    }

    let has_gpu = names.contains("acacia-gpu");
    let has_metal = names.contains("acacia-rhi-metal");
    let has_wgpu = names.contains("acacia-rhi-wgpu");
    let metal_target = target.graphics_backend() == GraphicsBackend::Metal;
    if metal_target && has_wgpu {
        return release_graph_error("non-Metal GPU backend 'acacia-rhi-wgpu'");
    }
    if !metal_target && has_metal {
        return release_graph_error("non-wgpu GPU backend 'acacia-rhi-metal'");
    }
    if has_gpu && metal_target && !has_metal {
        return release_graph_error("GPU graph without the target Metal backend");
    }
    if has_gpu && !metal_target && !has_wgpu {
        return release_graph_error("GPU graph without the target wgpu backend");
    }
    Ok(())
}

fn forbidden_release_package(name: &str) -> Option<&'static str> {
    if name == "libloading" {
        Some("dynamic library loading")
    } else if name == "notify" || name.starts_with("notify-debouncer-") {
        Some("hot-reload")
    } else if name == "acacia-editor" || name.starts_with("acacia-editor-") {
        Some("editor")
    } else if matches!(
        name,
        "acacia-build"
            | "acacia-import"
            | "acacia-import-cli"
            | "acacia-import-support"
            | "acacia-project"
    ) {
        Some("authoring")
    } else {
        None
    }
}

fn release_graph_error(forbidden: &str) -> Result<(), CliError> {
    Err(CliError::Other(format!(
        "generated release host graph contains forbidden runtime widening: {forbidden}"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    type NodeSpec<'a> = (&'a str, &'a [(&'a str, &'a str)], &'a [&'a str]);

    fn id(repr: &str) -> PackageId {
        PackageId {
            repr: repr.to_string(),
        }
    }

    fn metadata(packages: &[(&str, &str)], nodes: &[NodeSpec<'_>]) -> Metadata {
        let packages = packages
            .iter()
            .map(|(id, name)| {
                serde_json::json!({
                    "name": name,
                    "version": "0.0.0",
                    "id": id,
                    "dependencies": [],
                    "targets": [],
                    "features": {},
                    "manifest_path": format!("/{name}/Cargo.toml"),
                })
            })
            .collect::<Vec<_>>();
        let nodes = nodes
            .iter()
            .map(|(id, deps, features)| {
                let deps = deps
                    .iter()
                    .map(|(pkg, kind)| {
                        serde_json::json!({
                            "name": pkg,
                            "pkg": pkg,
                            "dep_kinds": [{
                                "kind": (!kind.is_empty()).then_some(*kind),
                                "target": null,
                            }],
                        })
                    })
                    .collect::<Vec<_>>();
                serde_json::json!({
                    "id": id,
                    "deps": deps,
                    "dependencies": [],
                    "features": features,
                })
            })
            .collect::<Vec<_>>();
        serde_json::from_value(serde_json::json!({
            "packages": packages,
            "workspace_members": [],
            "resolve": { "nodes": nodes, "root": null },
            "workspace_root": "/",
            "target_directory": "/target",
            "version": 1,
        }))
        .unwrap()
    }

    #[test]
    fn direct_dependency_uses_resolved_package_identity_not_dependency_key() {
        let graph = metadata(
            &[("plugin", "gameplay"), ("scripts", "acacia-script-rs")],
            &[("plugin", &[("scripts", "")], &[]), ("scripts", &[], &[])],
        );
        assert!(has_direct_normal_dependency(&graph, &id("plugin"), "acacia-script-rs").unwrap());
    }

    #[test]
    fn build_only_script_dependency_is_not_a_script_host() {
        let graph = metadata(
            &[("plugin", "gameplay"), ("scripts", "acacia-script-rs")],
            &[
                ("plugin", &[("scripts", "build")], &[]),
                ("scripts", &[], &[]),
            ],
        );
        assert!(!has_direct_normal_dependency(&graph, &id("plugin"), "acacia-script-rs").unwrap());
    }

    #[test]
    fn cargo_metadata_detects_a_renamed_target_specific_script_dependency() {
        let directory = tempfile::tempdir().unwrap();
        let plugin = directory.path().join("plugin");
        let scripts = directory.path().join("scripts");
        std::fs::create_dir_all(plugin.join("src")).unwrap();
        std::fs::create_dir_all(scripts.join("src")).unwrap();
        std::fs::write(plugin.join("src/lib.rs"), "").unwrap();
        std::fs::write(scripts.join("src/lib.rs"), "").unwrap();
        std::fs::write(
            scripts.join("Cargo.toml"),
            "[package]\nname = \"acacia-script-rs\"\nversion = \"0.0.0\"\nedition = \"2021\"\n[workspace]\n",
        )
        .unwrap();
        let plugin_manifest = "\
[package]
name = \"gameplay\"
version = \"0.0.0\"
edition = \"2021\"
[workspace]
[target.'cfg(target_os = \"macos\")'.dependencies]
script-api = { package = \"acacia-script-rs\", path = \"../scripts\" }
";
        std::fs::write(plugin.join("Cargo.toml"), plugin_manifest).unwrap();
        let parsed = toml::from_str(plugin_manifest).unwrap();

        assert!(plugin_directly_depends_on_rust_scripts(
            &plugin,
            "gameplay",
            &parsed,
            TargetPlatform::MacOS,
            false,
        )
        .unwrap());
        assert!(!plugin_directly_depends_on_rust_scripts(
            &plugin,
            "gameplay",
            &parsed,
            TargetPlatform::Linux,
            false,
        )
        .unwrap());
    }

    #[test]
    fn release_graph_rejects_normal_widening_but_ignores_build_tools() {
        let valid = metadata(
            &[
                ("host", "acacia-runtime-host"),
                ("gpu", "acacia-gpu"),
                ("metal", "acacia-rhi-metal"),
                ("tool", "acacia-editor-cli"),
            ],
            &[
                ("host", &[("gpu", ""), ("tool", "build")], &[]),
                ("gpu", &[("metal", "")], &[]),
                ("metal", &[], &[]),
                ("tool", &[], &["authoring"]),
            ],
        );
        let host_id = id("host");
        validate_release_graph(&valid, &host_id, TargetPlatform::MacOS).unwrap();

        let widened = metadata(
            &[
                ("host", "acacia-runtime-host"),
                ("app", "acacia-app"),
                ("loader", "libloading"),
            ],
            &[
                ("host", &[("app", "")], &[]),
                ("app", &[("loader", "")], &["native-plugin-dylib"]),
                ("loader", &[], &[]),
            ],
        );
        assert!(validate_release_graph(&widened, &host_id, TargetPlatform::MacOS).is_err());
    }

    #[test]
    fn release_graph_requires_the_platform_backend_for_gpu() {
        let graph = metadata(
            &[
                ("host", "acacia-runtime-host"),
                ("gpu", "acacia-gpu"),
                ("wgpu", "acacia-rhi-wgpu"),
            ],
            &[
                ("host", &[("gpu", "")], &[]),
                ("gpu", &[("wgpu", "")], &[]),
                ("wgpu", &[], &[]),
            ],
        );
        let host_id = id("host");
        assert!(validate_release_graph(&graph, &host_id, TargetPlatform::MacOS).is_err());
        validate_release_graph(&graph, &host_id, TargetPlatform::Linux).unwrap();
        validate_release_graph(&graph, &host_id, TargetPlatform::Ios).unwrap();
    }
}

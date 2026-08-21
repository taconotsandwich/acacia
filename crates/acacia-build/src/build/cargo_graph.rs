use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    ffi::OsString,
    path::Path,
    process::Command,
};

use cargo_metadata::{DepKindInfo, DependencyKind, Metadata, Node, NodeDep, PackageId, Resolve};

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
    package_id(&metadata, host_manifest_path, "acacia-runtime-host")?;
    let graph = release_graph_from_cargo_tree(host_manifest_path, ctx.target)?;
    validate_release_graph(&graph, ctx.target)?;
    Ok(())
}

fn cargo_metadata_command(manifest_path: &Path, target: TargetPlatform) -> Command {
    let mut command = cargo_command();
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

fn cargo_command() -> Command {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    Command::new(cargo)
}

fn release_graph_from_cargo_tree(
    manifest_path: &Path,
    target: TargetPlatform,
) -> Result<ReleaseGraph, CliError> {
    let description = "generated release host graph";
    let mut command = cargo_command();
    command
        .arg("tree")
        .arg("--manifest-path")
        .arg(manifest_path)
        .arg("--target")
        .arg(target.rust_target())
        .arg("--edges")
        .arg("normal")
        .arg("--prefix")
        .arg("none")
        .arg("--locked")
        .arg("--format")
        .arg("{p}\t{f}");
    let output = command.output().map_err(|error| {
        CliError::Other(format!(
            "failed to resolve {description} with cargo tree: {error}"
        ))
    })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(CliError::Other(format!(
            "failed to resolve {description} with cargo tree:\n{}",
            stderr.trim()
        )));
    }
    parse_release_graph(&String::from_utf8_lossy(&output.stdout))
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

fn dependency_is_normal(dependency: &NodeDep) -> bool {
    dependency.dep_kinds.is_empty()
        || dependency
            .dep_kinds
            .iter()
            .any(|kind: &DepKindInfo| kind.kind == DependencyKind::Normal)
}

#[derive(Debug, Default, Eq, PartialEq)]
struct ReleaseGraph {
    packages: BTreeMap<String, BTreeSet<String>>,
}

fn parse_release_graph(output: &str) -> Result<ReleaseGraph, CliError> {
    let mut graph = ReleaseGraph::default();
    for (index, raw_line) in output.lines().enumerate() {
        if raw_line.trim().is_empty() {
            continue;
        }
        let line = raw_line.strip_suffix(" (*)").unwrap_or(raw_line);
        let (package_spec, feature_list) = line.split_once('\t').ok_or_else(|| {
            CliError::Other(format!(
                "cargo tree returned malformed generated release host graph line {}",
                index + 1
            ))
        })?;
        let mut spec_parts = package_spec.split_whitespace();
        let package_name = spec_parts.next().ok_or_else(|| {
            CliError::Other(format!(
                "cargo tree returned malformed generated release host graph line {}",
                index + 1
            ))
        })?;
        let version = spec_parts.next().ok_or_else(|| {
            CliError::Other(format!(
                "cargo tree returned malformed generated release host graph line {}",
                index + 1
            ))
        })?;
        if version.strip_prefix('v').is_none_or(str::is_empty) {
            return Err(CliError::Other(format!(
                "cargo tree returned malformed generated release host graph line {}",
                index + 1
            )));
        }

        graph
            .packages
            .entry(package_name.to_string())
            .or_default()
            .extend(
                feature_list
                    .split(',')
                    .filter(|feature| !feature.is_empty())
                    .map(str::to_string),
            );
    }
    Ok(graph)
}

fn validate_release_graph(graph: &ReleaseGraph, target: TargetPlatform) -> Result<(), CliError> {
    for (package_name, features) in &graph.packages {
        if let Some(reason) = forbidden_release_package(package_name) {
            return release_graph_error(&format!("{reason} package '{package_name}'"));
        }
        for feature in features {
            let forbidden = feature == "authoring"
                || feature == "hot-reload"
                || feature.starts_with("editor-")
                || (package_name == "acacia-dylib" && feature == "loader")
                || (matches!(package_name.as_str(), "acacia-app" | "acacia-runtime")
                    && feature == "native-plugin-dylib");
            if forbidden {
                return release_graph_error(&format!("feature '{package_name}::{feature}'"));
            }
        }
    }

    let has_gpu = graph.packages.contains_key("acacia-gpu");
    let has_metal = graph.packages.contains_key("acacia-rhi-metal");
    let has_wgpu = graph.packages.contains_key("acacia-rhi-wgpu");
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
    fn parse_release_graph_handles_cargo_tree_output_and_merges_features() {
        let graph = parse_release_graph(
            "\
acacia-runtime-host v0.0.0 (/tmp/runtime-host)\t
acacia-app v0.1.0 (/tmp/acacia-app)\tnative-plugin-dylib,window
serde_derive v1.0.219 (proc-macro)\tdefault (*)
libloading v0.8.8\t
acacia-app v0.1.0 (/tmp/acacia-app)\tauthoring (*)
",
        )
        .unwrap();

        assert_eq!(
            graph.packages["acacia-app"],
            BTreeSet::from([
                "authoring".to_string(),
                "native-plugin-dylib".to_string(),
                "window".to_string(),
            ])
        );
        assert!(graph.packages["acacia-runtime-host"].is_empty());
        assert_eq!(
            graph.packages["serde_derive"],
            BTreeSet::from(["default".to_string()])
        );
        assert!(graph.packages["libloading"].is_empty());
    }

    #[test]
    fn release_graph_rejects_normal_widening_but_ignores_build_tools() {
        // Build dependencies are absent by construction because cargo tree uses --edges normal.
        let valid = ReleaseGraph {
            packages: BTreeMap::from([
                ("acacia-gpu".to_string(), BTreeSet::new()),
                ("acacia-rhi-metal".to_string(), BTreeSet::new()),
                ("acacia-runtime-host".to_string(), BTreeSet::new()),
            ]),
        };
        validate_release_graph(&valid, TargetPlatform::MacOS).unwrap();

        let widened = ReleaseGraph {
            packages: BTreeMap::from([
                (
                    "acacia-app".to_string(),
                    BTreeSet::from(["native-plugin-dylib".to_string()]),
                ),
                ("acacia-runtime-host".to_string(), BTreeSet::new()),
                ("libloading".to_string(), BTreeSet::new()),
            ]),
        };
        assert!(validate_release_graph(&widened, TargetPlatform::MacOS).is_err());
    }

    #[test]
    fn release_graph_requires_the_platform_backend_for_gpu() {
        let graph = ReleaseGraph {
            packages: BTreeMap::from([
                ("acacia-gpu".to_string(), BTreeSet::new()),
                ("acacia-rhi-wgpu".to_string(), BTreeSet::new()),
                ("acacia-runtime-host".to_string(), BTreeSet::new()),
            ]),
        };
        assert!(validate_release_graph(&graph, TargetPlatform::MacOS).is_err());
        validate_release_graph(&graph, TargetPlatform::Linux).unwrap();
        validate_release_graph(&graph, TargetPlatform::Ios).unwrap();
    }
}

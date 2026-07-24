use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    path::Path,
    process::Command,
};

use serde::Deserialize;

use crate::platform::{GraphicsBackend, TargetPlatform};

use super::{BuildContext, CliError};

#[derive(Debug, Deserialize)]
struct CargoMetadata {
    packages: Vec<CargoPackage>,
    resolve: Option<CargoResolve>,
}

#[derive(Debug, Deserialize)]
struct CargoPackage {
    id: String,
    name: String,
    manifest_path: std::path::PathBuf,
}

#[derive(Debug, Deserialize)]
struct CargoResolve {
    nodes: Vec<CargoNode>,
}

#[derive(Debug, Deserialize)]
struct CargoNode {
    id: String,
    #[serde(default)]
    deps: Vec<CargoNodeDependency>,
    #[serde(default)]
    features: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct CargoNodeDependency {
    pkg: String,
    #[serde(default)]
    dep_kinds: Vec<CargoDependencyKind>,
}

#[derive(Debug, Deserialize)]
struct CargoDependencyKind {
    kind: Option<String>,
}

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
    )?;
    let package_id = metadata.package_id(&manifest_path, package_name)?;
    metadata.has_direct_normal_dependency(&package_id, "acacia-script-rs")
}

pub(super) fn validate_release_host_graph(
    ctx: &BuildContext,
    host_manifest_path: &Path,
) -> Result<(), CliError> {
    let mut command = cargo_metadata_command(host_manifest_path, ctx.target);
    let metadata = run_cargo_metadata(&mut command, "generated release host graph")?;
    let host_id = metadata.package_id(host_manifest_path, "acacia-runtime-host")?;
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

fn run_cargo_metadata(command: &mut Command, description: &str) -> Result<CargoMetadata, CliError> {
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

impl CargoMetadata {
    fn package_id(&self, manifest_path: &Path, package_name: &str) -> Result<String, CliError> {
        let expected =
            std::fs::canonicalize(manifest_path).unwrap_or_else(|_| manifest_path.to_path_buf());
        self.packages
            .iter()
            .find(|package| {
                package.name == package_name
                    && std::fs::canonicalize(&package.manifest_path)
                        .unwrap_or_else(|_| package.manifest_path.clone())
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

    fn resolve(&self) -> Result<&CargoResolve, CliError> {
        self.resolve
            .as_ref()
            .ok_or_else(|| CliError::Other("cargo metadata returned no resolve graph".to_string()))
    }

    fn node(&self, id: &str) -> Result<&CargoNode, CliError> {
        self.resolve()?
            .nodes
            .iter()
            .find(|node| node.id == id)
            .ok_or_else(|| {
                CliError::Other(format!("cargo metadata resolve graph has no node '{id}'"))
            })
    }

    fn has_direct_normal_dependency(
        &self,
        package_id: &str,
        dependency_name: &str,
    ) -> Result<bool, CliError> {
        let package_names = self
            .packages
            .iter()
            .map(|package| (package.id.as_str(), package.name.as_str()))
            .collect::<HashMap<_, _>>();
        Ok(self.node(package_id)?.deps.iter().any(|dependency| {
            dependency_is_normal(dependency)
                && package_names.get(dependency.pkg.as_str()) == Some(&dependency_name)
        }))
    }

    fn normal_closure(&self, root_id: &str) -> Result<HashSet<String>, CliError> {
        let mut closure = HashSet::new();
        let mut pending = vec![root_id.to_string()];
        while let Some(id) = pending.pop() {
            if !closure.insert(id.clone()) {
                continue;
            }
            for dependency in &self.node(&id)?.deps {
                if dependency_is_normal(dependency) {
                    pending.push(dependency.pkg.clone());
                }
            }
        }
        Ok(closure)
    }
}

fn dependency_is_normal(dependency: &CargoNodeDependency) -> bool {
    dependency.dep_kinds.is_empty()
        || dependency
            .dep_kinds
            .iter()
            .any(|kind| kind.kind.as_deref().is_none_or(|kind| kind == "normal"))
}

fn validate_release_graph(
    metadata: &CargoMetadata,
    root_id: &str,
    target: TargetPlatform,
) -> Result<(), CliError> {
    let closure = metadata.normal_closure(root_id)?;
    let packages = metadata
        .packages
        .iter()
        .map(|package| (package.id.as_str(), package))
        .collect::<HashMap<_, _>>();
    let nodes = metadata
        .resolve()?
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), node))
        .collect::<HashMap<_, _>>();

    let mut names = HashSet::new();
    for id in &closure {
        let package = packages.get(id.as_str()).ok_or_else(|| {
            CliError::Other(format!("cargo metadata has no package record for '{id}'"))
        })?;
        let node = nodes.get(id.as_str()).ok_or_else(|| {
            CliError::Other(format!("cargo metadata has no resolve node for '{id}'"))
        })?;
        names.insert(package.name.as_str());

        if let Some(reason) = forbidden_release_package(&package.name) {
            return release_graph_error(&format!("{reason} package '{}'", package.name));
        }
        for feature in &node.features {
            let forbidden = feature == "authoring"
                || feature == "hot-reload"
                || feature.starts_with("editor-")
                || (package.name == "acacia-dylib" && feature == "loader")
                || (matches!(package.name.as_str(), "acacia-app" | "acacia-runtime")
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

    fn metadata(packages: &[(&str, &str)], nodes: &[NodeSpec<'_>]) -> CargoMetadata {
        CargoMetadata {
            packages: packages
                .iter()
                .map(|(id, name)| CargoPackage {
                    id: (*id).to_string(),
                    name: (*name).to_string(),
                    manifest_path: format!("/{name}/Cargo.toml").into(),
                })
                .collect(),
            resolve: Some(CargoResolve {
                nodes: nodes
                    .iter()
                    .map(|(id, deps, features)| CargoNode {
                        id: (*id).to_string(),
                        deps: deps
                            .iter()
                            .map(|(pkg, kind)| CargoNodeDependency {
                                pkg: (*pkg).to_string(),
                                dep_kinds: vec![CargoDependencyKind {
                                    kind: (!kind.is_empty()).then(|| (*kind).to_string()),
                                }],
                            })
                            .collect(),
                        features: features.iter().map(|value| (*value).to_string()).collect(),
                    })
                    .collect(),
            }),
        }
    }

    #[test]
    fn direct_dependency_uses_resolved_package_identity_not_dependency_key() {
        let graph = metadata(
            &[("plugin", "gameplay"), ("scripts", "acacia-script-rs")],
            &[("plugin", &[("scripts", "")], &[]), ("scripts", &[], &[])],
        );
        assert!(graph
            .has_direct_normal_dependency("plugin", "acacia-script-rs")
            .unwrap());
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
        assert!(!graph
            .has_direct_normal_dependency("plugin", "acacia-script-rs")
            .unwrap());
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
        validate_release_graph(&valid, "host", TargetPlatform::MacOS).unwrap();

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
        assert!(validate_release_graph(&widened, "host", TargetPlatform::MacOS).is_err());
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
        assert!(validate_release_graph(&graph, "host", TargetPlatform::MacOS).is_err());
        validate_release_graph(&graph, "host", TargetPlatform::Linux).unwrap();
        validate_release_graph(&graph, "host", TargetPlatform::Ios).unwrap();
    }
}

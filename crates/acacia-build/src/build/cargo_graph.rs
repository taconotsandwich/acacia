use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::Path,
    process::Command,
};

use acacia_project::manifest::{BuildHostKind, ProjectKind};
use camino::{Utf8Path, Utf8PathBuf};
use cargo_metadata::{Metadata, PackageId, Resolve};

use crate::platform::{GraphicsBackend, TargetPlatform};

use super::{BuildContext, CliError};

pub(super) fn plugin_target_directory(
    ctx: &BuildContext,
    plugin: &acacia_project::native_plugins::ResolvedNativePlugin,
    target_triple: &str,
    server: bool,
) -> Result<Utf8PathBuf, CliError> {
    let crate_dir = cargo_path(&plugin.crate_dir)?;
    let mut command = plugin_metadata_command(
        &super::workspace_root(),
        crate_dir,
        &plugin.cargo_manifest,
        &plugin.features,
        target_triple,
        server,
    )?;
    plugin_target_directory_from_command(ctx, crate_dir, &plugin.package_name, &mut command)
}

fn plugin_metadata_command(
    engine_root: &Path,
    crate_dir: &Utf8Path,
    cargo_manifest: &toml::Value,
    features: &acacia_project::native_plugin_features::NativePluginFeatures,
    target_triple: &str,
    server: bool,
) -> Result<Command, CliError> {
    let manifest_path = crate_dir.join("Cargo.toml");
    let mut command = cargo_metadata_command(engine_root, &manifest_path, target_triple)?;
    command.current_dir(crate_dir);
    acacia_project::native_plugins::configure_native_plugin_build(
        &mut command,
        cargo_manifest,
        features,
        server,
    );
    Ok(command)
}

fn plugin_target_directory_from_command(
    ctx: &BuildContext,
    crate_dir: &Utf8Path,
    package_name: &str,
    command: &mut Command,
) -> Result<Utf8PathBuf, CliError> {
    let manifest_path = crate_dir.join("Cargo.toml");
    let metadata = run_cargo_metadata(
        ctx,
        command,
        &format!("native plugin '{package_name}' dependency graph"),
    )
    .map_err(|error| {
        super::native_plugins::explain_engine_checkout(crate_dir.as_std_path(), error)
    })?;
    package_id(&metadata, &manifest_path, package_name)?;
    Ok(metadata.target_directory)
}

pub(super) fn validate_generated_host_graph(
    ctx: &BuildContext,
    host_manifest_path: &Path,
) -> Result<(), CliError> {
    let host_manifest_path = cargo_path(host_manifest_path)?;
    let mut command = cargo_metadata_command(
        &super::workspace_root(),
        host_manifest_path,
        ctx.rust_target(),
    )?;
    let metadata = run_cargo_metadata(ctx, &mut command, "generated release host graph")?;
    package_id(&metadata, host_manifest_path, "acacia-runtime-host")?;
    let mut graph = release_graph_from_cargo_tree(ctx, host_manifest_path, ctx.rust_target())?;
    graph.resolved_packages = resolved_packages(&metadata)?;
    validate_release_graph(
        &graph,
        ctx.target,
        ctx.host_kind(),
        ctx.manifest.project.kind,
        !ctx.native_plugin_outputs.is_empty(),
    )?;
    Ok(())
}

fn cargo_path(path: &Path) -> Result<&Utf8Path, CliError> {
    Utf8Path::from_path(path)
        .ok_or_else(|| CliError::Other(format!("Cargo path is not UTF-8: {path:?}")))
}

fn cargo_metadata_command(
    engine_root: &Path,
    manifest_path: &Utf8Path,
    target_triple: &str,
) -> Result<Command, CliError> {
    let mut command = cargo_command(engine_root)?;
    command
        .arg("metadata")
        .arg("--format-version")
        .arg("1")
        .arg("--manifest-path")
        .arg(manifest_path)
        .arg("--filter-platform")
        .arg(target_triple);
    Ok(command)
}

fn cargo_command(engine_root: &Path) -> Result<Command, CliError> {
    let mut command = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    acacia_engine_identity::toolchain::configure(&mut command, engine_root)
        .map_err(CliError::Other)?;
    Ok(command)
}

fn release_graph_from_cargo_tree(
    ctx: &BuildContext,
    manifest_path: &Utf8Path,
    target_triple: &str,
) -> Result<ReleaseGraph, CliError> {
    let description = "generated release host graph";
    let mut command = tree_command(&super::workspace_root(), manifest_path, target_triple)?;
    let output = ctx.run_command(&mut command, "resolve dependency graph with cargo tree")?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(CliError::Other(format!(
            "failed to resolve {description} with cargo tree:\n{}",
            stderr.trim()
        )));
    }
    parse_release_graph(&String::from_utf8_lossy(&output.stdout))
}

fn run_cargo_metadata(
    ctx: &BuildContext,
    command: &mut Command,
    description: &str,
) -> Result<Metadata, CliError> {
    let output = ctx.run_command(command, description)?;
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
    manifest_path: &Utf8Path,
    package_name: &str,
) -> Result<PackageId, CliError> {
    let expected = manifest_path
        .canonicalize()
        .unwrap_or_else(|_| manifest_path.as_std_path().to_path_buf());
    metadata
        .packages
        .iter()
        .find(|package| {
            package.name == package_name
                && package
                    .manifest_path
                    .canonicalize()
                    .unwrap_or_else(|_| package.manifest_path.as_std_path().to_path_buf())
                    == expected
        })
        .map(|package| package.id.clone())
        .ok_or_else(|| {
            CliError::Other(format!(
                "cargo metadata did not resolve package '{package_name}' from {manifest_path}"
            ))
        })
}

fn resolve(metadata: &Metadata) -> Result<&Resolve, CliError> {
    metadata
        .resolve
        .as_ref()
        .ok_or_else(|| CliError::Other("cargo metadata returned no resolve graph".to_string()))
}

#[derive(Debug, Default, Eq, PartialEq)]
struct ReleaseGraph {
    packages: BTreeMap<String, BTreeSet<String>>,
    resolved_packages: BTreeMap<String, BTreeSet<String>>,
}

fn resolved_packages(metadata: &Metadata) -> Result<BTreeMap<String, BTreeSet<String>>, CliError> {
    let package_names = metadata
        .packages
        .iter()
        .map(|package| (package.id.clone(), package.name.to_string()))
        .collect::<HashMap<_, _>>();
    let mut packages = BTreeMap::<String, BTreeSet<String>>::new();
    for node in &resolve(metadata)?.nodes {
        let package_name = package_names.get(&node.id).ok_or_else(|| {
            CliError::Other(format!(
                "cargo metadata resolve graph has unknown package '{}'",
                node.id
            ))
        })?;
        packages
            .entry(package_name.clone())
            .or_default()
            .extend(node.features.iter().map(ToString::to_string));
    }
    Ok(packages)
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

fn validate_release_graph(
    graph: &ReleaseGraph,
    target: TargetPlatform,
    host_kind: BuildHostKind,
    project_kind: ProjectKind,
    dylib_plugins: bool,
) -> Result<(), CliError> {
    if project_kind == ProjectKind::Tool
        && (host_kind.is_no_std()
            || !matches!(
                target,
                TargetPlatform::MacOS | TargetPlatform::Linux | TargetPlatform::Windows
            ))
    {
        return Err(CliError::Other(
            "tool projects require a desktop std host".to_owned(),
        ));
    }
    if host_kind.is_no_std() {
        validate_no_std_graph(graph, target)?;
    }
    let managed_loader = graph
        .packages
        .get("acacia-runtime")
        .is_some_and(|features| features.contains("scripting"))
        && graph
            .packages
            .get("acacia-script-cs")
            .is_some_and(|features| features.contains("dotnet"));

    for (package_name, features) in &graph.packages {
        if project_kind == ProjectKind::Tool {
            continue;
        }
        if let Some(reason) = forbidden_release_package(package_name) {
            return release_graph_error(&format!("{reason} package '{package_name}'"));
        }
        for feature in features {
            // Built plugin libraries ship beside the player, which loads them
            // through the same loader a dev player uses.
            let forbidden = feature == "authoring"
                || feature == "hot-reload"
                || feature.starts_with("editor-")
                || (package_name == "acacia-dylib"
                    && feature == "loader"
                    && !managed_loader
                    && !dylib_plugins)
                || (matches!(package_name.as_str(), "acacia-app" | "acacia-runtime")
                    && feature == "native-plugin-dylib"
                    && !dylib_plugins);
            if forbidden {
                return release_graph_error(&format!("feature '{package_name}::{feature}'"));
            }
        }
    }

    let expected_backend = rhi_backend_package(target.graphics_backend());
    if expected_backend != "acacia-rhi-wgpu"
        && graph
            .packages
            .get("acacia-gpu")
            .is_some_and(|features| features.contains("wgpu"))
    {
        return release_graph_error("feature 'acacia-gpu::wgpu' overriding the target backend");
    }
    for package in RHI_BACKEND_PACKAGES {
        // Authoring tools can open additional offscreen devices through explicit
        // backend factories. The application's default device still uses the
        // platform backend, enforced above and by its presence below.
        if project_kind == ProjectKind::Runtime
            && package != expected_backend
            && graph.packages.contains_key(package)
        {
            return release_graph_error(&format!(
                "GPU backend '{package}' on a target that links '{expected_backend}'"
            ));
        }
    }
    if graph.packages.contains_key("acacia-gpu") && !graph.packages.contains_key(expected_backend) {
        return release_graph_error(&format!(
            "GPU graph without the target backend '{expected_backend}'"
        ));
    }
    Ok(())
}

/// Every RHI backend crate, so the guard proves the two the target does not
/// link are absent instead of only checking the one pair it happens to know.
const RHI_BACKEND_PACKAGES: [&str; 3] = ["acacia-rhi-metal", "acacia-rhi-wgpu", "acacia-rhi-ash"];

fn rhi_backend_package(backend: GraphicsBackend) -> &'static str {
    // A release player links exactly one backend, and matching here makes a
    // fourth `GraphicsBackend` a compile error rather than an unguarded graph.
    match backend {
        GraphicsBackend::Metal => "acacia-rhi-metal",
        GraphicsBackend::Wgpu => "acacia-rhi-wgpu",
        GraphicsBackend::Ash => "acacia-rhi-ash",
    }
}

fn validate_no_std_graph(graph: &ReleaseGraph, target: TargetPlatform) -> Result<(), CliError> {
    if graph.resolved_packages.contains_key("acacia-runtime") {
        return no_std_graph_error("package 'acacia-runtime'");
    }
    if graph.resolved_packages.contains_key("tokio") {
        return no_std_graph_error("package 'tokio'");
    }
    for (package_name, features) in &graph.resolved_packages {
        if package_name.starts_with("acacia-") && features.contains("std") {
            return no_std_graph_error(&format!("feature '{package_name}::std'"));
        }
    }
    if target == TargetPlatform::Bare && graph.resolved_packages.contains_key("libc") {
        return no_std_graph_error("package 'libc' for bare target");
    }
    Ok(())
}

fn forbidden_release_package(name: &str) -> Option<&'static str> {
    // `libloading` is deliberately absent. It is what a runtime would load a
    // plugin with, but it is equally what `ash` opens the Vulkan loader with
    // and what `dlib` opens Wayland with, so forbidding it by name forbids
    // every release build off the Metal path -- Linux and Windows both. The
    // widening it stood for is caught where it is actually switched on, as the
    // `acacia-dylib::loader` and `native-plugin-dylib` features below.
    if name == "notify" || name.starts_with("notify-debouncer-") {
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

fn no_std_graph_error(finding: &str) -> Result<(), CliError> {
    Err(CliError::GeneratedNoStdHostGraphStdWidening {
        finding: finding.to_string(),
    })
}

#[cfg(test)]
#[path = "../tests/build/cargo_graph/mod.rs"]
mod tests;

fn tree_command(
    engine_root: &Path,
    manifest_path: &Utf8Path,
    target_triple: &str,
) -> Result<Command, CliError> {
    let mut command = cargo_command(engine_root)?;
    command
        .arg("tree")
        .arg("--manifest-path")
        .arg(manifest_path)
        .arg("--target")
        .arg(target_triple)
        .arg("--edges")
        .arg("normal")
        .arg("--prefix")
        .arg("none")
        .arg("--locked")
        .arg("--format")
        .arg("{p}\t{f}");
    Ok(command)
}

#[cfg(test)]
#[path = "../tests/build/cargo_graph/toolchain.rs"]
mod toolchain_tests;

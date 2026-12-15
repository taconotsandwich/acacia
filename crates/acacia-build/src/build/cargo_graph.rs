use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::Path,
    process::Command,
};

use acacia_core::ShaderBackend;
use acacia_project::manifest::{BuildHostKind, ProjectKind};
use camino::{Utf8Path, Utf8PathBuf};
use cargo_metadata::{Metadata, PackageId, Resolve};

use crate::platform::{BuildProfile, TargetPlatform};

use super::{BuildContext, BuildError, runtime::DylibPluginMode};

pub(super) fn plugin_target_directory(
    ctx: &BuildContext,
    plugin: &acacia_project::native_plugins::ResolvedNativePlugin,
    target_triple: &str,
    server: bool,
) -> Result<Utf8PathBuf, BuildError> {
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
) -> Result<Command, BuildError> {
    let manifest_path = crate_dir.join("Cargo.toml");
    let mut command = cargo_metadata_command(engine_root, &manifest_path, target_triple)?;
    command.current_dir(crate_dir);
    acacia_project::native_plugins::configure_native_plugin_build(&mut command, cargo_manifest, features, server);
    Ok(command)
}

fn plugin_target_directory_from_command(
    ctx: &BuildContext,
    crate_dir: &Utf8Path,
    package_name: &str,
    command: &mut Command,
) -> Result<Utf8PathBuf, BuildError> {
    let manifest_path = crate_dir.join("Cargo.toml");
    let metadata = run_cargo_metadata(
        ctx,
        command,
        &format!("native plugin '{package_name}' dependency graph"),
    )
    .map_err(|error| super::native_plugins::explain_engine_checkout(crate_dir.as_std_path(), error))?;
    package_id(&metadata, &manifest_path, package_name)?;
    Ok(metadata.target_directory)
}

/// What a generated host graph may link, decided by the build it serves.
#[derive(Clone, Copy, Debug)]
struct GeneratedHostPolicy {
    profile: BuildProfile,
    target: TargetPlatform,
    host_kind: BuildHostKind,
    project_kind: ProjectKind,
    plugins: DylibPluginMode,
}

impl GeneratedHostPolicy {
    /// The policy of the build `ctx` describes. Its plugin mode is the one
    /// `DylibPluginMode::for_build` gives the host's features.
    fn for_build(ctx: &BuildContext) -> Self {
        Self {
            profile: ctx.profile,
            target: ctx.target,
            host_kind: ctx.host_kind(),
            project_kind: ctx.manifest.project.kind,
            plugins: DylibPluginMode::for_build(ctx),
        }
    }
}

pub(super) fn validate_generated_host_graph(ctx: &BuildContext, host_manifest_path: &Path) -> Result<(), BuildError> {
    let host_manifest_path = cargo_path(host_manifest_path)?;
    let mut command = cargo_metadata_command(&super::workspace_root(), host_manifest_path, ctx.rust_target())?;
    let metadata = run_cargo_metadata(ctx, &mut command, HOST_GRAPH)?;
    package_id(&metadata, host_manifest_path, "acacia-runtime-host")?;
    let mut graph = host_graph_from_cargo_tree(ctx, host_manifest_path, ctx.rust_target())?;
    graph.resolved_packages = resolved_packages(&metadata)?;
    validate_host_graph(&graph, &GeneratedHostPolicy::for_build(ctx))
}

const HOST_GRAPH: &str = "generated host graph";

fn cargo_path(path: &Path) -> Result<&Utf8Path, BuildError> {
    Utf8Path::from_path(path).ok_or_else(|| {
        crate::error::HostBuildError::NonUtf8CargoPath {
            path: path.to_path_buf(),
        }
        .into()
    })
}

fn cargo_metadata_command(
    engine_root: &Path,
    manifest_path: &Utf8Path,
    target_triple: &str,
) -> Result<Command, BuildError> {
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

fn cargo_command(engine_root: &Path) -> Result<Command, BuildError> {
    let mut command = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    acacia_engine_identity::toolchain::configure(&mut command, engine_root)?;
    Ok(command)
}

fn host_graph_from_cargo_tree(
    ctx: &BuildContext,
    manifest_path: &Utf8Path,
    target_triple: &str,
) -> Result<HostGraph, BuildError> {
    let mut command = tree_command(&super::workspace_root(), manifest_path, target_triple)?;
    let output = ctx.run_command(&mut command, "resolve dependency graph with cargo tree")?;
    if !output.status.success() {
        return Err(crate::error::HostBuildError::CargoTreeNonZeroExit {
            status: output.status,
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        }
        .into());
    }
    parse_host_graph(&String::from_utf8_lossy(&output.stdout))
}

fn run_cargo_metadata(ctx: &BuildContext, command: &mut Command, description: &str) -> Result<Metadata, BuildError> {
    let output = ctx.run_command(command, description)?;
    if !output.status.success() {
        return Err(crate::error::HostBuildError::CargoMetadataNonZeroExit {
            description: description.to_owned(),
            status: output.status,
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        }
        .into());
    }
    serde_json::from_slice(&output.stdout).map_err(|source| {
        crate::error::HostBuildError::InvalidCargoMetadataJson {
            description: description.to_owned(),
            source,
        }
        .into()
    })
}

fn package_id(metadata: &Metadata, manifest_path: &Utf8Path, package_name: &str) -> Result<PackageId, BuildError> {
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
            crate::error::HostBuildError::UnresolvedCargoPackage {
                package: package_name.to_owned(),
                manifest_path: manifest_path.to_string(),
            }
            .into()
        })
}

fn resolve(metadata: &Metadata) -> Result<&Resolve, BuildError> {
    metadata
        .resolve
        .as_ref()
        .ok_or_else(|| crate::error::HostBuildError::MissingCargoResolveGraph.into())
}

#[derive(Debug, Default, Eq, PartialEq)]
struct HostGraph {
    packages: BTreeMap<String, BTreeSet<String>>,
    resolved_packages: BTreeMap<String, BTreeSet<String>>,
}

fn resolved_packages(metadata: &Metadata) -> Result<BTreeMap<String, BTreeSet<String>>, BuildError> {
    let package_names = metadata
        .packages
        .iter()
        .map(|package| (package.id.clone(), package.name.to_string()))
        .collect::<HashMap<_, _>>();
    let mut packages = BTreeMap::<String, BTreeSet<String>>::new();
    for node in &resolve(metadata)?.nodes {
        let package_name =
            package_names
                .get(&node.id)
                .ok_or_else(|| crate::error::HostBuildError::UnknownResolvePackage {
                    package_id: node.id.to_string(),
                })?;
        packages
            .entry(package_name.clone())
            .or_default()
            .extend(node.features.iter().map(ToString::to_string));
    }
    Ok(packages)
}

fn parse_host_graph(output: &str) -> Result<HostGraph, BuildError> {
    let mut graph = HostGraph::default();
    for (index, raw_line) in output.lines().enumerate() {
        if raw_line.trim().is_empty() {
            continue;
        }
        let line = raw_line.strip_suffix(" (*)").unwrap_or(raw_line);
        let (package_spec, feature_list) = line
            .split_once('\t')
            .ok_or(crate::error::HostBuildError::MalformedCargoTreeLine { line: index + 1 })?;
        let mut spec_parts = package_spec.split_whitespace();
        let package_name = spec_parts
            .next()
            .ok_or(crate::error::HostBuildError::MalformedCargoTreeLine { line: index + 1 })?;
        let version = spec_parts
            .next()
            .ok_or(crate::error::HostBuildError::MalformedCargoTreeLine { line: index + 1 })?;
        if version.strip_prefix('v').is_none_or(str::is_empty) {
            return Err(crate::error::HostBuildError::MalformedCargoTreeLine { line: index + 1 }.into());
        }

        graph.packages.entry(package_name.to_string()).or_default().extend(
            feature_list
                .split(',')
                .filter(|feature| !feature.is_empty())
                .map(str::to_string),
        );
    }
    Ok(graph)
}

fn validate_host_graph(graph: &HostGraph, policy: &GeneratedHostPolicy) -> Result<(), BuildError> {
    let GeneratedHostPolicy {
        profile,
        target,
        host_kind,
        project_kind,
        plugins,
    } = *policy;
    if project_kind == ProjectKind::Tool
        && (host_kind.is_no_std()
            || !matches!(
                target,
                TargetPlatform::MacOS | TargetPlatform::Linux | TargetPlatform::Windows
            ))
    {
        return Err(crate::error::HostBuildError::ToolRequiresDesktopStdHost.into());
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
    let loads_libraries = plugins != DylibPluginMode::NoLibraries;
    let reloads_libraries = plugins == DylibPluginMode::Reload;

    for (package_name, features) in &graph.packages {
        if project_kind == ProjectKind::Tool {
            continue;
        }
        if let Some(reason) = forbidden_host_package(package_name, reloads_libraries) {
            return host_graph_error(profile, &format!("{reason} package '{package_name}'"));
        }
        for feature in features {
            // Built plugin libraries ship beside the player, which loads them
            // through one loader in every profile. Only the plugin mode that
            // reloads them links the watcher behind the `hot-reload` chain.
            let forbidden = feature == "authoring"
                || (feature == "hot-reload"
                    && !(reloads_libraries && HOT_RELOAD_PACKAGES.contains(&package_name.as_str())))
                || feature.starts_with("editor-")
                || (package_name == "acacia-dylib" && feature == "loader" && !managed_loader && !loads_libraries)
                || (matches!(package_name.as_str(), "acacia-app" | "acacia-runtime")
                    && feature == "native-plugin-dylib"
                    && !loads_libraries);
            if forbidden {
                return host_graph_error(profile, &format!("feature '{package_name}::{feature}'"));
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
        return host_graph_error(profile, "feature 'acacia-gpu::wgpu' overriding the target backend");
    }
    for package in RHI_BACKEND_PACKAGES {
        // Authoring tools can open additional offscreen devices through explicit
        // backend factories. The application's default device still uses the
        // platform backend, enforced above and by its presence below.
        if project_kind == ProjectKind::Runtime && package != expected_backend && graph.packages.contains_key(package) {
            return host_graph_error(
                profile,
                &format!("GPU backend '{package}' on a target that links '{expected_backend}'"),
            );
        }
    }
    if graph.packages.contains_key("acacia-gpu") && !graph.packages.contains_key(expected_backend) {
        return host_graph_error(
            profile,
            &format!("GPU graph without the target backend '{expected_backend}'"),
        );
    }
    Ok(())
}

/// The crates whose `hot-reload` feature forms the reload chain from
/// `acacia-runtime` down to the `acacia-dylib` watcher.
const HOT_RELOAD_PACKAGES: [&str; 3] = ["acacia-runtime", "acacia-app", "acacia-dylib"];

/// Every RHI backend crate, so the guard proves the two the target does not
/// link are absent instead of only checking the one pair it happens to know.
const RHI_BACKEND_PACKAGES: [&str; 3] = ["acacia-rhi-metal", "acacia-rhi-wgpu", "acacia-rhi-ash"];

fn rhi_backend_package(backend: ShaderBackend) -> &'static str {
    // A player links exactly one backend, and matching here makes a
    // fourth `ShaderBackend` a compile error rather than an unguarded graph.
    match backend {
        ShaderBackend::Metal => "acacia-rhi-metal",
        ShaderBackend::Wgpu => "acacia-rhi-wgpu",
        ShaderBackend::Ash => "acacia-rhi-ash",
    }
}

fn validate_no_std_graph(graph: &HostGraph, target: TargetPlatform) -> Result<(), BuildError> {
    if graph.resolved_packages.contains_key("acacia-runtime") {
        return no_std_graph_error("package 'acacia-runtime'");
    }
    if graph.resolved_packages.contains_key("tokio") {
        return no_std_graph_error("package 'tokio'");
    }
    // `graph.packages` lists the packages the host links, each with the
    // features it links them with. `resolved_packages` unions a package's
    // features over every build role, so it names `std` for a crate that a
    // proc-macro on the build host uses with `std`.
    for (package_name, features) in &graph.packages {
        if package_name.starts_with("acacia-") && features.contains("std") {
            return no_std_graph_error(&format!("feature '{package_name}::std'"));
        }
    }
    if target == TargetPlatform::Bare && graph.resolved_packages.contains_key("libc") {
        return no_std_graph_error("package 'libc' for bare target");
    }
    Ok(())
}

fn forbidden_host_package(name: &str, reloads_libraries: bool) -> Option<&'static str> {
    // `libloading` is deliberately absent. It is what a runtime would load a
    // plugin with, but it is equally what `ash` opens the Vulkan loader with
    // and what `dlib` opens Wayland with, so forbidding it by name forbids
    // every player off the Metal path -- Linux and Windows both. The
    // widening it stood for is caught where it is actually switched on, as the
    // `acacia-dylib::loader` and `native-plugin-dylib` features.
    if (name == "notify" || name.starts_with("notify-debouncer-")) && !reloads_libraries {
        Some("hot-reload")
    } else if name == "acacia-editor" || name.starts_with("acacia-editor-") {
        Some("editor")
    } else if matches!(
        name,
        "acacia-build" | "acacia-import" | "acacia-import-cli" | "acacia-import-support" | "acacia-project"
    ) {
        Some("authoring")
    } else {
        None
    }
}

fn host_graph_error(profile: BuildProfile, forbidden: &str) -> Result<(), BuildError> {
    let profile = match profile {
        BuildProfile::Dev => "dev",
        BuildProfile::Release => "release",
    };
    Err(crate::error::HostBuildError::ForbiddenRuntimeWidening {
        profile,
        forbidden: forbidden.to_owned(),
    }
    .into())
}

fn no_std_graph_error(finding: &str) -> Result<(), BuildError> {
    Err(BuildError::GeneratedNoStdHostGraphStdWidening {
        finding: finding.to_string(),
    })
}

#[cfg(test)]
#[path = "../tests/build/cargo_graph/mod.rs"]
mod tests;

fn tree_command(engine_root: &Path, manifest_path: &Utf8Path, target_triple: &str) -> Result<Command, BuildError> {
    let mut command = cargo_command(engine_root)?;
    command
        .arg("tree")
        .arg("--manifest-path")
        .arg(manifest_path)
        .arg("--target")
        .arg(target_triple)
        .arg("--edges")
        .arg("normal,no-proc-macro")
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

use std::{
    collections::{BTreeSet, HashSet},
    path::{Path, PathBuf},
};

use acacia_asset::RuntimeRole;
use acacia_core::ShaderBackend;
use acacia_engine_packages::{
    CargoFeatureContext, ResolvedEnginePackages, cargo_feature_entries_for_package, runtime_cargo_features_for_package,
    server_runtime_cargo_features_for_package,
};
use acacia_project::manifest::{BuildFeaturesSection, ProjectKind, TracingLevel};

use crate::platform::{BuildProfile, TargetPlatform};

use super::{
    BuildContext, BuildError,
    node_capabilities::{NodeDimensions, PackedNodeCapabilities},
};

pub(super) const RUNTIME_BUILD_RECEIPT: &str = "runtime-build.toml";
pub(super) const RUNTIME_BUILD_RECEIPT_VERSION: u32 = 0;

#[derive(Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RuntimeBuildReceipt {
    pub(super) engine_identity: acacia_engine_identity::EngineBuildIdentity,
    #[serde(deserialize_with = "receipt_version")]
    pub(super) version: u32,
    pub(super) package: String,
    pub(super) subcommand: String,
    pub(super) locked: bool,
    pub(super) default_features: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) cargo_features: Option<String>,
}

fn receipt_version<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    let version = <u32 as serde::Deserialize>::deserialize(deserializer)?;
    if version != RUNTIME_BUILD_RECEIPT_VERSION {
        return Err(serde::de::Error::custom(format!(
            "runtime build receipt: unsupported version {version}; expected {RUNTIME_BUILD_RECEIPT_VERSION}"
        )));
    }
    Ok(version)
}

pub(super) fn step_compile_runtime(
    ctx: &mut BuildContext,
    shader_library: Option<&Path>,
    node_capabilities: &PackedNodeCapabilities,
) -> Result<PathBuf, BuildError> {
    if ctx.host_kind().is_no_std() {
        return super::no_std_host::compile_no_std_host(ctx);
    }
    if ctx.target == TargetPlatform::Bare {
        return Err(BuildError::BareHostUnsupported);
    }
    super::gamepad::report(&ctx.manifest.build.features, ctx.target);
    let plugins = ctx.host_plugins.clone();
    super::embedded_host::compile_embedded_host_runtime(ctx, &plugins, shader_library, node_capabilities)
}

pub(super) fn remove_runtime_build_receipt(build_dir: &Path) -> Result<(), BuildError> {
    let path = build_dir.join(RUNTIME_BUILD_RECEIPT);
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn write_runtime_build_receipt(
    ctx: &BuildContext,
    package: &str,
    subcommand: &str,
    cargo_features: Option<&str>,
) -> Result<(), BuildError> {
    acacia_engine_identity::capture::require_unchanged(&ctx.engine_source_root, &ctx.engine_identity)?;
    let build_dir = ctx.paths.product_dir();
    let receipt = RuntimeBuildReceipt {
        engine_identity: ctx.engine_identity.clone(),
        version: RUNTIME_BUILD_RECEIPT_VERSION,
        package: package.to_string(),
        subcommand: subcommand.to_string(),
        locked: true,
        // The runtime is always compiled with `--no-default-features`; its
        // capability surface is driven entirely by the explicit package-derived
        // feature list (see step_compile_runtime).
        default_features: false,
        cargo_features: cargo_features.map(str::to_string),
    };
    let encoded =
        toml::to_string_pretty(&receipt).map_err(crate::error::HostBuildError::SerializeRuntimeBuildReceipt)?;
    std::fs::create_dir_all(build_dir)?;
    std::fs::write(build_dir.join(RUNTIME_BUILD_RECEIPT), encoded)?;
    Ok(())
}

pub(super) fn runtime_uses_host_target(target: TargetPlatform, role: RuntimeRole) -> bool {
    let platform_matches = if role.is_server() {
        target.is_native_host()
    } else {
        target == TargetPlatform::detect_host()
    };
    platform_matches && runtime_target_abi_matches_host(target, host_rust_target_environment())
}

pub(super) fn runtime_target_abi_matches_host(target: TargetPlatform, host_environment: &str) -> bool {
    target != TargetPlatform::Windows || host_environment == "gnu"
}

fn host_rust_target_environment() -> &'static str {
    if cfg!(target_env = "msvc") {
        "msvc"
    } else if cfg!(target_env = "gnu") {
        "gnu"
    } else {
        ""
    }
}

pub(super) fn snapshot_host_runtime_artifact(
    target: TargetPlatform,
    cargo_artifact_dir: &Path,
    snapshot_dir: &Path,
) -> Result<PathBuf, BuildError> {
    let filename = super::runtime_stage::runtime_artifact_name(target)?;
    let source = cargo_artifact_dir.join(filename);
    if !source.is_file() {
        return Err(crate::error::HostBuildError::MissingHostRuntimeArtifact { path: source }.into());
    }

    std::fs::create_dir_all(snapshot_dir)?;
    let snapshot = snapshot_dir.join(filename);
    std::fs::copy(&source, &snapshot)?;
    Ok(snapshot)
}

pub(super) fn runtime_cargo_features_for_build(packages: &ResolvedEnginePackages, role: RuntimeRole) -> Vec<String> {
    let mut features = Vec::new();
    let mut seen_features = HashSet::new();
    for package in packages.enabled() {
        let package_features = if role.is_server() {
            server_runtime_cargo_features_for_package(package)
        } else {
            runtime_cargo_features_for_package(package)
        };
        for feature in package_features {
            if seen_features.insert(*feature) {
                features.push((*feature).to_string());
            }
        }
    }
    if role.is_server() {
        features.push("server".to_string());
    }
    features
}

/// The dimension features `package` turns on in a player.
pub(super) fn package_dimension_features(package: &str) -> impl Iterator<Item = &'static str> {
    cargo_feature_entries_for_package(CargoFeatureContext::Runtime, package)
        .iter()
        .copied()
        .filter(|entry| matches!(*entry, "dimension-2d" | "dimension-3d"))
}

/// The dimension features a runtime needs in either role: those of the nodes it
/// packs, and those of the enabled packages. A renderer has no server features
/// of its own, but the server of a 2D game still simulates 2D nodes, which its
/// scripts can also create when no packed node is 2D.
pub(super) fn dimension_cargo_features(packages: &ResolvedEnginePackages, nodes: NodeDimensions) -> Vec<String> {
    packages
        .enabled()
        .iter()
        .flat_map(|package| package_dimension_features(package))
        .chain(nodes.cargo_features())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(str::to_owned)
        .collect()
}

/// The `acacia-runtime` feature that links wgpu next to the target's native
/// backend, for a project that links more than the player's one backend.
pub(super) fn graphics_backend_cargo_feature(target: TargetPlatform, kind: ProjectKind) -> Option<&'static str> {
    let wgpu_is_extra = target.graphics_backend() != ShaderBackend::Wgpu
        && target.linked_graphics_backends(kind).contains(&ShaderBackend::Wgpu);
    wgpu_is_extra.then_some("wgpu-alternative")
}

/// The `acacia-runtime` feature that enables desktop native file dialogs. On
/// only for desktop client builds that include `acacia-window`; off for
/// servers, web, mobile, bare-metal, and windowless clients.
pub(super) fn native_dialogs_cargo_feature(
    target: TargetPlatform,
    role: RuntimeRole,
    packages: &ResolvedEnginePackages,
) -> Option<&'static str> {
    let is_desktop = matches!(
        target,
        TargetPlatform::Windows
            | TargetPlatform::Linux
            | TargetPlatform::SteamOS
            | TargetPlatform::Fedora
            | TargetPlatform::Ubuntu
            | TargetPlatform::MacOS
    );
    (is_desktop && !role.is_server() && packages.contains("acacia-window")).then_some("native-dialogs")
}

/// Combine the project's runtime capabilities with the target's gamepad
/// backend and the selected profile's tooling or log ceiling.
pub(super) fn build_features_cargo_features(
    features: &BuildFeaturesSection,
    profile: BuildProfile,
    target: TargetPlatform,
) -> Vec<String> {
    let mut list = features.runtime_cargo_features();
    if super::gamepad::select(features, target) == super::gamepad::GamepadBackend::Gilrs {
        list.push("gamepad");
    }
    match profile {
        BuildProfile::Dev => {
            // The boot subscriber reads RUST_LOG. Remote inspection stays
            // inert unless --inspect or ACACIA_INSPECT_LISTEN is configured.
            list.extend(["env-filter", "profiler", "remote-inspection"]);
        }
        BuildProfile::Release => {
            // tracing keeps the least verbose release_max_level_* feature.
            // These levels can tighten the workspace's release_max_level_info pin.
            match features.tracing_level {
                TracingLevel::Off => list.push("tracing-max-off"),
                TracingLevel::Error => list.push("tracing-max-error"),
                TracingLevel::Warn => list.push("tracing-max-warn"),
                TracingLevel::Info | TracingLevel::Debug | TracingLevel::Trace => {}
            }
        }
    }
    list.into_iter().map(str::to_owned).collect()
}

/// How a std player treats the native plugin libraries its build ships.
/// The generated host's features and the check of its graph both read this
/// one value, so the host never links more than the check admits.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum DylibPluginMode {
    /// No plugin library ships, so the player links no native loader.
    NoLibraries,
    /// Libraries ship and load once at boot.
    Load,
    /// Libraries ship, load at boot and reload when they change on disk.
    /// Only a dev build with `[build.features] hot_reload` reloads.
    Reload,
}

impl DylibPluginMode {
    pub(super) fn for_build(ctx: &BuildContext) -> Self {
        Self::new(
            !ctx.native_plugin_outputs.is_empty(),
            ctx.profile,
            ctx.manifest.build.features.hot_reload,
        )
    }

    pub(super) fn new(ships_libraries: bool, profile: BuildProfile, hot_reload: bool) -> Self {
        match (ships_libraries, profile, hot_reload) {
            (false, _, _) => Self::NoLibraries,
            (true, BuildProfile::Dev, true) => Self::Reload,
            (true, _, _) => Self::Load,
        }
    }

    /// The `acacia-runtime` features that select this mode.
    pub(super) fn cargo_features(self) -> &'static [&'static str] {
        match self {
            Self::NoLibraries => &[],
            Self::Load => &["native-plugin-dylib"],
            Self::Reload => &["native-plugin-dylib", "hot-reload"],
        }
    }
}

// iOS builds the runtime through `cargo rustc` (not `cargo build`) so that
// `runtime_cargo_target_args` can pass `--crate-type staticlib`, restricting the
// build to the single archive the generated Xcode project consumes. Every other
// target uses `cargo build`.
pub(super) fn runtime_cargo_subcommand(target: TargetPlatform) -> Result<&'static str, BuildError> {
    Ok(match target {
        TargetPlatform::Ios | TargetPlatform::IosSimulator => "rustc",
        TargetPlatform::Bare => return Err(BuildError::BareHostUnsupported),
        TargetPlatform::Windows
        | TargetPlatform::Linux
        | TargetPlatform::SteamOS
        | TargetPlatform::Fedora
        | TargetPlatform::Ubuntu
        | TargetPlatform::MacOS
        | TargetPlatform::Android
        | TargetPlatform::Web => "build",
    })
}

pub(super) fn runtime_cargo_target_args(target: TargetPlatform) -> Result<Vec<&'static str>, BuildError> {
    Ok(match target {
        // iOS links the generated `acacia-runtime-host` library statically into
        // the app binary (the Xcode project force-loads `libacacia_runtime.a`).
        // A `-dynamiclib` link would fail on iOS because
        // `NativeAotRuntime::from_static` binds the managed NativeAOT entry
        // points as `extern "C"` symbols resolved only at the final app link
        // against `GameAssembly.a`. `cargo rustc --lib --crate-type staticlib`
        // pins the compile to that single archive.
        TargetPlatform::Ios | TargetPlatform::IosSimulator => {
            vec!["--lib", "--crate-type", "staticlib"]
        }
        // Android needs the cdylib (`libacacia_runtime.so`) for JNI loading.
        TargetPlatform::Android => vec!["--lib"],
        TargetPlatform::Web => vec!["--lib"],
        TargetPlatform::Windows
        | TargetPlatform::Linux
        | TargetPlatform::SteamOS
        | TargetPlatform::Fedora
        | TargetPlatform::Ubuntu
        | TargetPlatform::MacOS => {
            vec!["--bin", "acacia-runtime"]
        }
        TargetPlatform::Bare => return Err(BuildError::BareHostUnsupported),
    })
}
